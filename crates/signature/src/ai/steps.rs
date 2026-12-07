//! What an AI run is doing now, read from its stream: the window shows it as a small line
//! ("Thinking", "Laying out", "Drawing images"). The answer is JSON written in the schema's key
//! order, so the keys it has reached tell the step. A tool that sends its answer in one piece
//! (Codex) stays at "thinking" until the answer comes.

use hyperbox_ai::Event;

/// A step of the run, as the window names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// The tool started and thinks before it writes.
    Thinking,
    /// It writes the design's HTML.
    LayingOut,
    /// It writes the fields, the links and the colour.
    Details,
    /// It writes its own images.
    Drawing,
    /// The provider is busy and the tool tries again.
    Retrying,
    /// Hyperbox draws or fetches the answer's images.
    Images,
    /// The tool searches or reads the web.
    Web,
    /// The tool downloads a file.
    Downloading,
    /// The tool works on an image (resizes, crops, converts).
    EditingImage,
    /// The tool runs another command or works with files.
    Working,
}

impl Step {
    /// The id the window reads.
    pub fn id(self) -> &'static str {
        match self {
            Step::Thinking => "thinking",
            Step::LayingOut => "layout",
            Step::Details => "details",
            Step::Drawing => "drawing",
            Step::Retrying => "retrying",
            Step::Images => "images",
            Step::Web => "web",
            Step::Downloading => "download",
            Step::EditingImage => "image",
            Step::Working => "working",
        }
    }
}

/// Follows a run's events and tells each new step once.
#[derive(Debug, Default)]
pub struct Steps {
    /// The answer so far (only what tells the step is looked at).
    text: String,
    now: Option<Step>,
}

impl Steps {
    /// The step after `event`, when it changed.
    pub fn on(&mut self, event: &Event) -> Option<Step> {
        let next = match event {
            Event::Started | Event::Activity => self
                .now
                .filter(|s| *s != Step::Retrying)
                .or(Some(Step::Thinking)),
            Event::Retrying { .. } => Some(Step::Retrying),
            Event::Tool { name, detail } => Some(tool_step(name, detail)),
            // After a tool, the tool thinks again until it calls the next or writes.
            Event::ToolDone { .. } => Some(Step::Thinking),
            Event::Delta(piece) => {
                // A key name can arrive split over two pieces: keep enough of the tail.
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

    fn answer_step(&self) -> Step {
        let at = |key: &str| self.text.rfind(&format!("\"{key}\""));
        let images = at("images").filter(|&i| self.text[i..].contains('{'));
        let html = at("html");
        let details = ["name", "title", "company", "phone", "links", "accent"]
            .iter()
            .filter_map(|k| at(k))
            .filter(|&i| html.is_none_or(|h| i > h))
            .max();
        if images.is_some() {
            Step::Drawing
        } else if details.is_some() {
            Step::Details
        } else if html.is_some() {
            Step::LayingOut
        } else {
            Step::Thinking
        }
    }
}

/// The step a tool call is: by the tool's name, and for a shell command by its first program.
fn tool_step(name: &str, detail: &str) -> Step {
    let name = name.to_ascii_lowercase();
    if name.contains("web") || name.contains("fetch") || name.contains("search") {
        return Step::Web;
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
            return Step::EditingImage;
        }
        if has(&["curl", "wget"]) {
            return Step::Downloading;
        }
    }
    Step::Working
}

#[cfg(test)]
mod tests {
    use super::*;
    use hyperbox_ai::RetryReason;

    fn delta(s: &str) -> Event {
        Event::Delta(s.into())
    }

    #[test]
    fn follows_the_answer_through_its_keys() {
        let mut s = Steps::default();
        assert_eq!(s.on(&Event::Started), Some(Step::Thinking));
        assert_eq!(s.on(&Event::Activity), None, "the same step is told once");
        assert_eq!(s.on(&delta("{\"design\":\"ai\",")), None);
        // The key arrives in two pieces.
        assert_eq!(s.on(&delta("\"ht")), None);
        assert_eq!(
            s.on(&delta("ml\":\"<table><tr><td data-hb=\\\"name\\\">")),
            Some(Step::LayingOut)
        );
        // A mark inside the HTML is no field key.
        assert_eq!(s.on(&delta("Lina</td></tr></table>\",")), None);
        assert_eq!(
            s.on(&delta("\"name\":\"Lina\",\"links\":[]")),
            Some(Step::Details)
        );
        assert_eq!(s.on(&delta(",\"images\":[]")), None, "no image to draw");
        assert_eq!(s.on(&delta("")), None);
        let mut s = Steps::default();
        s.on(&delta("{\"html\":\"x\",\"images\":[{\"id\":\"m\""));
        assert_eq!(s.now, Some(Step::Drawing));
    }

    #[test]
    fn tool_calls_name_their_step() {
        let mut s = Steps::default();
        let tool = |name: &str, detail: &str| Event::Tool {
            name: name.into(),
            detail: detail.into(),
        };
        assert_eq!(s.on(&tool("WebSearch", "yahoo logo svg")), Some(Step::Web));
        assert_eq!(
            s.on(&tool("Bash", "curl -sL https://example.com/y.svg -o y.svg")),
            Some(Step::Downloading)
        );
        assert_eq!(
            s.on(&tool(
                "Bash",
                "cd /tmp && /usr/bin/magick y.svg -resize 96x96 y.png"
            )),
            Some(Step::EditingImage)
        );
        assert_eq!(s.on(&tool("Bash", "ls -la")), Some(Step::Working));
        assert_eq!(
            s.on(&Event::ToolDone {
                ok: true,
                output: String::new()
            }),
            Some(Step::Thinking)
        );
    }

    #[test]
    fn a_retry_shows_until_the_tool_goes_on() {
        let mut s = Steps::default();
        s.on(&Event::Started);
        let retry = Event::Retrying {
            attempt: 1,
            max_attempts: Some(3),
            delay: None,
            reason: RetryReason::Overloaded,
        };
        assert_eq!(s.on(&retry), Some(Step::Retrying));
        assert_eq!(s.on(&Event::Activity), Some(Step::Thinking));
    }
}
