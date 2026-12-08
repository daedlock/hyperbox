//! A stack as a file: what happened (a panic, a fatal signal, a hang), the frames innermost
//! first, the modules that hold them and the events before it. The signal handler writes the
//! same text without the modules; the next start adds them from the module snapshot.

use std::fs;
use std::io;
use std::path::Path;

use crate::crumbs::{self, Crumb};
use crate::modules::{self, Module};
use crate::names;
use crate::signal::MAX_FRAMES;
use crate::unwind;

const HEADER: &str = "hyperbox stack 1";
/// The longest panic text kept.
const LONGEST_MESSAGE: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Panic,
    Signal,
    Hang,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Panic => "panic",
            Kind::Signal => "signal",
            Kind::Hang => "hang",
        }
    }

    fn parse(text: &str) -> Option<Kind> {
        match text {
            "panic" => Some(Kind::Panic),
            "signal" => Some(Kind::Signal),
            "hang" => Some(Kind::Hang),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub addr: u64,
    /// The exported name from this process, for a frame in a library the server has no
    /// symbols for.
    pub function: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stack {
    pub kind: Kind,
    /// The signal number of a [`Kind::Signal`].
    pub signal: Option<i32>,
    /// It happened on the watched (GUI) thread.
    pub gui_thread: bool,
    /// When, in ms since the Unix epoch.
    pub at: u64,
    /// A panic's text, only when it was static text in the code: a formatted message can hold
    /// mail data.
    pub message: Option<String>,
    pub frames: Vec<Frame>,
    /// The modules that hold a frame.
    pub modules: Vec<Module>,
    pub crumbs: Vec<Crumb>,
}

/// The calling thread's stack, for a panic. `skip` drops the innermost frames (the hook and the
/// panic machinery). Not for a signal handler: it allocates.
#[inline(never)]
pub fn capture(kind: Kind, gui_thread: bool, message: Option<&str>, skip: usize) -> Stack {
    let mut frames = [0u64; MAX_FRAMES];
    let len = unwind::here(&mut frames);
    let skip = skip.min(len.saturating_sub(1));
    Stack::live(kind, gui_thread, message, &frames[skip..len])
}

/// The stack of the last run's fatal signal: the handler's file at `report`, with the modules
/// of the snapshot at `modules`.
pub fn read_native(report: &Path, modules: &Path) -> Option<Stack> {
    let mut stack = Stack::parse(&fs::read_to_string(report).ok()?)?;
    stack.attach(modules::read_modules(modules));
    stack.name_frames();
    Some(stack)
}

impl Stack {
    /// A stack of this process from its frames.
    pub fn live(kind: Kind, gui_thread: bool, message: Option<&str>, frames: &[u64]) -> Stack {
        let mut stack = Stack {
            kind,
            signal: None,
            gui_thread,
            at: crumbs::now_ms(),
            message: message.map(one_line),
            frames: frames
                .iter()
                .map(|&addr| Frame {
                    addr,
                    function: None,
                })
                .collect(),
            modules: Vec::new(),
            crumbs: crumbs::recent(),
        };
        stack.attach(modules::loaded());
        stack.name_frames();
        stack
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        fs::write(path, self.to_text())
    }

    pub fn load(path: &Path) -> Option<Stack> {
        Stack::parse(&fs::read_to_string(path).ok()?)
    }

    /// The module that holds `frame`.
    pub fn module_of(&self, frame: &Frame) -> Option<&Module> {
        self.modules.iter().find(|m| m.holds(frame.addr))
    }

    fn to_text(&self) -> String {
        let mut out = format!(
            "{HEADER}\nkind {}\nthread {}\ntime {}\n",
            self.kind.as_str(),
            if self.gui_thread { "gui" } else { "other" },
            self.at
        );
        if let Some(signal) = self.signal {
            out += &format!("signal {signal}\n");
        }
        if let Some(message) = &self.message {
            out += &format!("message {message}\n");
        }
        for c in &self.crumbs {
            out += &format!("crumb {} {}\n", c.at, c.name);
        }
        for f in &self.frames {
            out += &match &f.function {
                Some(name) => format!("frame {:x} {name}\n", f.addr),
                None => format!("frame {:x}\n", f.addr),
            };
        }
        out += &Module::lines(&self.modules);
        out + "end\n"
    }

    fn parse(text: &str) -> Option<Stack> {
        let mut lines = text.lines();
        if lines.next()? != HEADER {
            return None;
        }
        let mut stack = Stack {
            kind: Kind::Signal,
            signal: None,
            gui_thread: false,
            at: 0,
            message: None,
            frames: Vec::new(),
            modules: Vec::new(),
            crumbs: Vec::new(),
        };
        let mut kind = None;
        for line in lines {
            let (key, value) = line.split_once(' ').unwrap_or((line, ""));
            match key {
                "kind" => kind = Kind::parse(value),
                "signal" => stack.signal = value.parse().ok(),
                "thread" => stack.gui_thread = value == "gui",
                "time" => stack.at = value.parse().unwrap_or(0),
                "message" => stack.message = Some(one_line(value)),
                "crumb" => {
                    if let Some((at, name)) = value.split_once(' ') {
                        stack.crumbs.push(Crumb {
                            at: at.parse().unwrap_or(0),
                            name: name.to_owned(),
                        });
                    }
                }
                "frame" => {
                    let (addr, name) = value.split_once(' ').unwrap_or((value, ""));
                    if let Ok(addr) = u64::from_str_radix(addr, 16) {
                        stack.frames.push(Frame {
                            addr,
                            function: (!name.is_empty()).then(|| name.to_owned()),
                        });
                    }
                }
                "module" => stack.modules.extend(Module::parse(line)),
                _ => {}
            }
        }
        stack.kind = kind?;
        (!stack.frames.is_empty()).then_some(stack)
    }

    /// Keeps the modules of `all` that hold a frame.
    fn attach(&mut self, all: Vec<Module>) {
        let mut used: Vec<Module> = all
            .into_iter()
            .filter(|m| self.frames.iter().any(|f| m.holds(f.addr)))
            .collect();
        used.dedup();
        if !used.is_empty() {
            self.modules = used;
        }
    }

    /// Names each frame in a library that this process has loaded too: the same module (by
    /// its ID) at this process's address.
    fn name_frames(&mut self) {
        let here = modules::loaded();
        for (i, frame) in self.frames.iter_mut().enumerate() {
            if frame.function.is_some() {
                continue;
            }
            let Some(then) = self.modules.iter().find(|m| m.holds(frame.addr)) else {
                continue;
            };
            let Some(now) = here.iter().find(|m| m.debug_id == then.debug_id) else {
                continue;
            };
            // A return address points after its call: one byte back is inside the call, in the
            // calling function (the innermost frame is the instruction itself).
            let back = u64::from(i > 0);
            let addr = frame.addr - then.base + now.base - back;
            frame.function = names::symbol(addr);
        }
    }
}

/// One line of printable text, at most [`LONGEST_MESSAGE`] bytes.
fn one_line(text: &str) -> String {
    let mut out: String = text
        .chars()
        .map(|c| {
            if c.is_ascii_graphic() || c == ' ' {
                c
            } else {
                ' '
            }
        })
        .collect();
    if out.len() > LONGEST_MESSAGE {
        out.truncate(LONGEST_MESSAGE);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stack_reads_back_as_it_was_written() {
        crumbs::crumb("app.mail.thread.opened");
        let stack = capture(Kind::Panic, true, Some("called `Option::unwrap()`"), 0);
        assert!(!stack.frames.is_empty());
        assert!(!stack.modules.is_empty());
        assert!(
            stack
                .frames
                .iter()
                .all(|f| stack.module_of(f).is_some() || f.addr == 0)
        );
        let again = Stack::parse(&stack.to_text()).unwrap();
        assert_eq!(again, stack);
    }

    #[test]
    fn a_frame_in_libc_gets_its_name() {
        let stack = Stack::live(
            Kind::Hang,
            true,
            None,
            &[libc::getpid as *const () as usize as u64 + 1],
        );
        let name = stack.frames[0].function.as_deref().unwrap_or_default();
        assert!(name.contains("getpid"), "{name:?}");
    }

    #[test]
    fn text_from_elsewhere_is_one_short_line() {
        assert_eq!(one_line("a\nb"), "a b");
        assert_eq!(one_line(&"x".repeat(900)).len(), LONGEST_MESSAGE);
        assert!(Stack::parse("not a stack").is_none());
    }
}
