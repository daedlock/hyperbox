//! What a run is doing now, read from its events: a window shows it as a small line ("Searching
//! the web", "Laying out the signature"). Two sources tell the step:
//! - the agent's tool calls (`Event::Tool`): the web, a download, image work, other work;
//! - the answer as it is written: it is JSON in the schema's key order, so the last key the
//!   answer has reached tells what the agent writes now. Each task names its keys' steps.
//!
//! A backend that sends its answer in one piece (Codex) stays at "thinking" until it comes.

use crate::Event;

/// Steps every run can take, by their ids: a window maps each id to its words.
pub const THINKING: &str = "thinking";
pub const RETRYING: &str = "retrying";
pub const WEB: &str = "web";
pub const DOWNLOADING: &str = "download";
pub const EDITING_IMAGE: &str = "image";
pub const WORKING: &str = "working";

/// The tool a Claude Code answer with a schema is written through: not a step of its own.
const ANSWER_TOOL: &str = "StructuredOutput";

/// Follows a run's events and tells each new step once.
#[derive(Debug, Default)]
pub struct Steps {
    /// The answer's keys and the step each one starts: `("html", "layout")`.
    keys: &'static [(&'static str, &'static str)],
    /// The answer so far.
    text: String,
    now: Option<&'static str>,
}

impl Steps {
    /// `keys`: the answer's keys that start a step of their own, with the step's id. A key whose
    /// value is empty (`[]`, `""`, `null`) starts nothing.
    pub fn new(keys: &'static [(&'static str, &'static str)]) -> Steps {
        Steps {
            keys,
            ..Steps::default()
        }
    }

    /// The step after `event`, when it changed.
    pub fn on(&mut self, event: &Event) -> Option<&'static str> {
        let next = match event {
            Event::Started | Event::Activity => {
                self.now.filter(|s| *s != RETRYING).or(Some(THINKING))
            }
            Event::Retrying { .. } => Some(RETRYING),
            Event::Tool { name, .. } if name == ANSWER_TOOL => None,
            Event::Tool { name, detail } => Some(tool_step(name, detail)),
            // After a tool, the agent thinks again until it calls the next one or writes.
            Event::ToolDone { .. } => Some(THINKING),
            Event::Delta(piece) => {
                self.text.push_str(piece);
                Some(self.answer_step())
            }
            Event::Finished(_) => None,
        };
        match next {
            Some(step) if Some(step) != self.now => {
                self.now = Some(step);
                Some(step)
            }
            _ => None,
        }
    }

    /// The step of the last key the answer has reached with a value.
    fn answer_step(&self) -> &'static str {
        self.keys
            .iter()
            .filter_map(|(key, step)| {
                let at = self.text.rfind(&format!("\"{key}\""))?;
                let value = self.text[at + key.len() + 2..]
                    .trim_start()
                    .strip_prefix(':')?
                    .trim_start();
                let empty = ["[]", "\"\"", "null"].iter().any(|e| value.starts_with(e))
                    || (value.starts_with('[') && value[1..].trim_start().starts_with(']'));
                (!value.is_empty() && !empty).then_some((at, *step))
            })
            .max_by_key(|(at, _)| *at)
            .map_or(THINKING, |(_, step)| step)
    }
}

/// The step a tool call is: by the tool's name, and for a shell command by its programs.
fn tool_step(name: &str, detail: &str) -> &'static str {
    let name = name.to_ascii_lowercase();
    if name.contains("web") || name.contains("fetch") || name.contains("search") {
        return WEB;
    }
    if name == "bash" || name == "shell" {
        let words: Vec<&str> = detail
            .split(|c: char| c.is_whitespace() || c == ';' || c == '&' || c == '|')
            .filter(|w| !w.is_empty())
            .collect();
        let has = |programs: &[&str]| {
            words
                .iter()
                .any(|w| programs.contains(&w.rsplit('/').next().unwrap_or(w)))
        };
        if has(&[
            "magick",
            "convert",
            "rsvg-convert",
            "inkscape",
            "vips",
            "ffmpeg",
            "sips",
            "pngquant",
            "optipng",
        ]) {
            return EDITING_IMAGE;
        }
        if has(&["curl", "wget"]) {
            return DOWNLOADING;
        }
    }
    WORKING
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::RetryReason;

    const KEYS: &[(&str, &str)] = &[
        ("html", "layout"),
        ("name", "details"),
        ("links", "details"),
        ("images", "drawing"),
    ];

    fn delta(s: &str) -> Event {
        Event::Delta(s.into())
    }

    #[test]
    fn follows_the_answer_through_its_keys() {
        let mut s = Steps::new(KEYS);
        assert_eq!(s.on(&Event::Started), Some(THINKING));
        assert_eq!(s.on(&Event::Activity), None, "the same step is told once");
        assert_eq!(s.on(&delta("{\"design\":\"ai\",")), None);
        // The key arrives in two pieces.
        assert_eq!(s.on(&delta("\"ht")), None);
        assert_eq!(
            s.on(&delta("ml\":\"<table><tr><td data-hb=\\\"name\\\">")),
            Some("layout")
        );
        // A mark inside the HTML is no key.
        assert_eq!(s.on(&delta("Lina</td></tr></table>\",")), None);
        assert_eq!(
            s.on(&delta("\"name\":\"Lina\",\"links\":[]")),
            Some("details")
        );
        assert_eq!(s.on(&delta(",\"images\": [ ]")), None, "no image to draw");
        let mut s = Steps::new(KEYS);
        s.on(&delta("{\"html\":\"x\",\"images\":[{\"id\":\"m\""));
        assert_eq!(s.now, Some("drawing"));
    }

    #[test]
    fn tool_calls_name_their_step() {
        let mut s = Steps::default();
        let tool = |name: &str, detail: &str| Event::Tool {
            name: name.into(),
            detail: detail.into(),
        };
        assert_eq!(s.on(&tool("WebSearch", "yahoo logo svg")), Some(WEB));
        assert_eq!(
            s.on(&tool("Bash", "curl -sL https://example.com/y.svg -o y.svg")),
            Some(DOWNLOADING)
        );
        assert_eq!(
            s.on(&tool(
                "Bash",
                "cd /tmp && /usr/bin/magick y.svg -resize 96x96 y.png"
            )),
            Some(EDITING_IMAGE)
        );
        assert_eq!(s.on(&tool("Bash", "ls -la")), Some(WORKING));
        assert_eq!(s.on(&tool(ANSWER_TOOL, "")), None, "the answer is no step");
        assert_eq!(
            s.on(&Event::ToolDone {
                ok: true,
                output: String::new()
            }),
            Some(THINKING)
        );
    }

    #[test]
    fn a_retry_shows_until_the_backend_goes_on() {
        let mut s = Steps::default();
        s.on(&Event::Started);
        let retry = Event::Retrying {
            attempt: 1,
            max_attempts: Some(3),
            delay: None,
            reason: RetryReason::Overloaded,
        };
        assert_eq!(s.on(&retry), Some(RETRYING));
        assert_eq!(s.on(&Event::Activity), Some(THINKING));
    }
}
