//! A task: what one run asks, with its schema and its limits; and the answer.

use std::time::Duration;

use serde_json::Value;

/// One request to the AI backend. The data rule: a task holds only what the task needs, and mail
/// only when the task is about that mail.
#[derive(Debug, Clone)]
pub struct Task {
    /// Hyperbox's own instructions for this kind of task. It goes on the backend's command line,
    /// which other programs of this user can see: it must hold only Hyperbox's fixed text,
    /// never the person's data.
    pub system_prompt: String,
    /// The request with the person's data. It goes to the backend on stdin, never on the command
    /// line.
    pub prompt: String,
    /// The JSON Schema of the answer: an object schema. For Codex every property must be in
    /// `required` and `additionalProperties` must be `false` (OpenAI's strict mode).
    pub schema: Value,
    /// A model id from [`crate::AiBackend::models`], or another id the backend takes; `None` is the
    /// tool's default.
    pub model: Option<String>,
    pub limits: Limits,
    /// `None`: the tool runs with no tools at all (no files, no commands, no web). A folder: the
    /// tool runs as it normally does, with its own tools (the shell, the web, files), in this
    /// folder, and it may leave files there for the caller. The caller makes the folder and
    /// removes it after the run.
    pub workspace: Option<std::path::PathBuf>,
}

/// How long and how much a run may take.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// From start to answer.
    pub total: Duration,
    /// With no line of output. A retry that the backend announces extends it by its delay.
    pub idle: Duration,
    /// One line of the backend's output; a longer line ends the run.
    pub max_line: usize,
    /// All of the backend's output.
    pub max_output: usize,
    /// The time between the stop signal and the kill.
    pub stop_grace: Duration,
}

impl Limits {
    /// For a run with tools: downloads and image work take minutes, and a tool call can be
    /// quiet for a while.
    pub fn with_tools() -> Limits {
        Limits {
            total: Duration::from_secs(420),
            idle: Duration::from_secs(150),
            ..Limits::default()
        }
    }
}

impl Default for Limits {
    fn default() -> Limits {
        Limits {
            total: Duration::from_secs(180),
            idle: Duration::from_secs(90),
            max_line: 1024 * 1024,
            max_output: 16 * 1024 * 1024,
            stop_grace: Duration::from_millis(1500),
        }
    }
}

/// The largest prompt Hyperbox sends (Claude Code refuses more than 10 MB on stdin).
pub(crate) const MAX_PROMPT_BYTES: usize = 8 * 1024 * 1024;

/// The backend's structured answer, checked against the task's schema.
#[derive(Debug, Clone, PartialEq)]
pub struct Answer {
    pub value: Value,
    /// The model that answered, when the backend says.
    pub model: Option<String>,
}

/// Checks an answer against the schema's top level: the type, the required keys and the type
/// of each property that is there. The backends check the full schema; this check makes sure that
/// a backend that ignored it never reaches the UI.
pub(crate) fn check_answer(schema: &Value, value: &Value) -> Result<(), String> {
    if let Some(expected) = schema.get("type")
        && !type_matches(expected, value)
    {
        return Err("the answer has the wrong type".into());
    }
    let Some(object) = value.as_object() else {
        return Ok(());
    };
    if let Some(required) = schema.get("required").and_then(Value::as_array) {
        for key in required.iter().filter_map(Value::as_str) {
            if !object.contains_key(key) {
                return Err(format!("the answer has no \"{}\"", printable_key(key)));
            }
        }
    }
    if let Some(properties) = schema.get("properties").and_then(Value::as_object) {
        for (key, property) in properties {
            if let (Some(found), Some(expected)) = (object.get(key), property.get("type"))
                && !type_matches(expected, found)
            {
                return Err(format!(
                    "\"{}\" in the answer has the wrong type",
                    printable_key(key)
                ));
            }
        }
    }
    Ok(())
}

/// Schema keys are Hyperbox's own, but keep a strange one out of messages.
fn printable_key(key: &str) -> &str {
    if key.len() <= 64 && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        key
    } else {
        "a key"
    }
}

fn type_matches(expected: &Value, value: &Value) -> bool {
    match expected {
        Value::String(name) => one_type_matches(name, value),
        Value::Array(names) => names
            .iter()
            .filter_map(Value::as_str)
            .any(|name| one_type_matches(name, value)),
        _ => true,
    }
}

fn one_type_matches(name: &str, value: &Value) -> bool {
    match name {
        "object" => value.is_object(),
        "array" => value.is_array(),
        "string" => value.is_string(),
        "boolean" => value.is_boolean(),
        "null" => value.is_null(),
        "number" => value.is_number(),
        "integer" => value.is_i64() || value.is_u64(),
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn schema() -> Value {
        json!({
            "type": "object",
            "properties": {
                "name": {"type": "string"},
                "html": {"type": "string"},
                "lines": {"type": "array", "items": {"type": "string"}},
                "phone": {"type": ["string", "null"]}
            },
            "required": ["name", "html"],
            "additionalProperties": false
        })
    }

    #[test]
    fn accepts_a_matching_answer() {
        let answer = json!({"name": "Lina", "html": "<p>Lina</p>", "lines": ["a"], "phone": null});
        assert_eq!(check_answer(&schema(), &answer), Ok(()));
    }

    #[test]
    fn refuses_missing_keys_and_wrong_types() {
        assert_eq!(
            check_answer(&schema(), &json!({"name": "Lina"})),
            Err("the answer has no \"html\"".into())
        );
        assert_eq!(
            check_answer(&schema(), &json!({"name": 3, "html": ""})),
            Err("\"name\" in the answer has the wrong type".into())
        );
        assert_eq!(
            check_answer(&schema(), &json!(["not", "an", "object"])),
            Err("the answer has the wrong type".into())
        );
        assert_eq!(
            check_answer(&schema(), &json!({"name": "a", "html": "b", "phone": 5})),
            Err("\"phone\" in the answer has the wrong type".into())
        );
    }

    #[test]
    fn integer_is_not_a_float() {
        let schema = json!({"type": "object", "properties": {"n": {"type": "integer"}}});
        assert!(check_answer(&schema, &json!({"n": 2})).is_ok());
        assert!(check_answer(&schema, &json!({"n": 2.5})).is_err());
    }
}
