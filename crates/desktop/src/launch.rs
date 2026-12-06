//! What a launch of Hyperbox asks for, from the desktop (`linux::application`, D-Bus
//! activation), from Launch Services on macOS or from a second start's command line.

use crate::mailto::Mailto;

/// What a launch asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Launch {
    /// Show the window.
    Open,
    /// Show the window and start a new message (the desktop entry's `compose` action).
    Compose,
    /// Show the window and start a new message from a `mailto:` link.
    Mailto(Mailto),
}

impl Launch {
    /// The launch for the links or arguments `links`: a new message from the first `mailto:`
    /// link, else the window. Other links (files) are not opened.
    pub fn of_links<'a>(links: impl IntoIterator<Item = &'a str>) -> Self {
        links
            .into_iter()
            .find_map(Mailto::parse)
            .map_or(Self::Open, Self::Mailto)
    }
}

/// One launch: what it asks for and the compositor's activation token (empty without one).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub launch: Launch,
    pub token: String,
}

/// The desktop entry's action names (`Actions=` in `email.hyperbox.Hyperbox.desktop`).
pub const COMPOSE_ACTION: &str = "compose";
