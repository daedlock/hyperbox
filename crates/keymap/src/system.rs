//! The operating system the keymap runs on: the keys it takes before any app sees them, and the
//! keys that type a character there.
//!
//! Keys are Qt's portable text: on macOS `Ctrl` is Command and `Meta` is Control.

use crate::key::{Chord, Key, Mods, Named, Sequence};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Os {
    Linux,
    MacOs,
    Windows,
}

impl Os {
    /// The system this build runs on.
    pub fn current() -> Os {
        if cfg!(target_os = "macos") {
            Os::MacOs
        } else if cfg!(target_os = "windows") {
            Os::Windows
        } else {
            Os::Linux
        }
    }

    /// The keys the system or the desktop takes before the app: a person cannot give one to an
    /// action, as it would never run (macOS logs out on Command Shift Q).
    fn keys(self) -> &'static [&'static str] {
        match self {
            Os::MacOs => MACOS,
            Os::Windows => WINDOWS,
            Os::Linux => LINUX,
        }
    }

    /// The system takes one of the presses of `keys`.
    pub fn takes(self, keys: &Sequence) -> bool {
        keys.chords().iter().any(|&chord| self.takes_press(chord))
    }

    fn takes_press(self, chord: Chord) -> bool {
        // The Windows key and Super belong to the desktop (Start, the window tiling, Hyprland's
        // and GNOME's own keys). On macOS `Meta` is Control, which apps use.
        if self != Os::MacOs && chord.mods.contains(Mods::META) {
            return true;
        }
        let press = Sequence::single(chord);
        self.keys().iter().any(|text| {
            Sequence::parse(text)
                .expect("a system key parses")
                .same_press(&press)
        })
    }

    /// The press types a character in a text field: a printable key or Space with no Ctrl, Alt
    /// or Meta; on macOS with Option too (Option S types "ß").
    pub fn types_text(self, chord: Chord) -> bool {
        let typing = matches!(chord.key, Key::Char(_) | Key::Named(Named::Space));
        let mut mods = chord.mods.without(Mods::SHIFT);
        if self == Os::MacOs {
            mods = mods.without(Mods::ALT);
        }
        typing && mods.is_empty()
    }
}

/// macOS's own keys (System Settings › Keyboard › Keyboard Shortcuts, and the app menu that
/// macOS gives every app).
const MACOS: &[&str] = &[
    // Log out, at once or after a question; lock the screen; force quit.
    "Ctrl+Shift+Q",
    "Ctrl+Alt+Shift+Q",
    "Ctrl+Meta+Q",
    "Ctrl+Alt+Esc",
    "Ctrl+Alt+Shift+Esc",
    // Switch apps and windows.
    "Ctrl+Tab",
    "Ctrl+Shift+Tab",
    "Ctrl+`",
    "Ctrl+Shift+`",
    // Hide this app, hide the others.
    "Ctrl+H",
    "Ctrl+Alt+H",
    // Spotlight, a Finder search, the input source, the emoji picker.
    "Ctrl+Space",
    "Ctrl+Alt+Space",
    "Meta+Space",
    "Meta+Alt+Space",
    "Ctrl+Meta+Space",
    // Screenshots and recording.
    "Ctrl+Shift+3",
    "Ctrl+Shift+4",
    "Ctrl+Shift+5",
    "Ctrl+Shift+6",
    "Ctrl+Meta+Shift+3",
    "Ctrl+Meta+Shift+4",
    // Show or hide the Dock; the Help menu's search.
    "Ctrl+Alt+D",
    "Ctrl+?",
    // Mission Control, the app's windows, the spaces.
    "Meta+Up",
    "Meta+Down",
    "Meta+Left",
    "Meta+Right",
    // Keyboard navigation: the menu bar, the Dock, the window, the toolbar, the floating window,
    // the full keyboard access switch, the status menus; the accessibility options.
    "Meta+F1",
    "Meta+F2",
    "Meta+F3",
    "Meta+F4",
    "Meta+F5",
    "Meta+F6",
    "Meta+F7",
    "Meta+F8",
    "Ctrl+Alt+F5",
];

/// Windows's own keys besides the Windows key: switch windows, close, the window menu, Start,
/// the Task Manager and the security screen.
const WINDOWS: &[&str] = &[
    "Alt+Tab",
    "Alt+Shift+Tab",
    "Alt+Esc",
    "Alt+F4",
    "Alt+Space",
    "Ctrl+Esc",
    "Ctrl+Shift+Esc",
    "Ctrl+Alt+Delete",
];

/// The keys the Linux desktops share besides Super: switch and close windows, the window menu,
/// the session's end, the virtual terminals.
const LINUX: &[&str] = &[
    "Alt+Tab",
    "Alt+Shift+Tab",
    "Alt+F4",
    "Alt+Space",
    "Ctrl+Alt+Delete",
    "Ctrl+Alt+Backspace",
    "Ctrl+Alt+F1",
    "Ctrl+Alt+F2",
    "Ctrl+Alt+F3",
    "Ctrl+Alt+F4",
    "Ctrl+Alt+F5",
    "Ctrl+Alt+F6",
    "Ctrl+Alt+F7",
    "Ctrl+Alt+F8",
    "Ctrl+Alt+F9",
    "Ctrl+Alt+F10",
    "Ctrl+Alt+F11",
    "Ctrl+Alt+F12",
];

#[cfg(test)]
mod tests {
    use super::*;

    fn press(text: &str) -> Chord {
        Sequence::parse(text).unwrap().chords()[0]
    }

    #[test]
    fn every_system_key_parses() {
        for os in [Os::Linux, Os::MacOs, Os::Windows] {
            for text in os.keys() {
                assert!(Sequence::parse(text).is_ok(), "{os:?} {text}");
            }
        }
    }

    #[test]
    fn each_system_takes_its_own_keys() {
        let seq = |text| Sequence::parse(text).unwrap();
        assert!(Os::MacOs.takes(&seq("Ctrl+Shift+Q")));
        assert!(!Os::Linux.takes(&seq("Ctrl+Shift+Q")));
        assert!(Os::MacOs.takes(&seq("Ctrl+Shift+#")), "# is Shift 3");
        assert!(Os::Windows.takes(&seq("Meta+E")));
        assert!(Os::Linux.takes(&seq("Meta+Return")));
        assert!(
            !Os::MacOs.takes(&seq("Meta+E")),
            "Control E is the app's on macOS"
        );
        assert!(Os::Linux.takes(&seq("G,Alt+F4")), "a later step counts too");
        assert!(!Os::Linux.takes(&seq("Ctrl+Shift+L")));
    }

    #[test]
    fn option_types_on_macos() {
        assert!(Os::MacOs.types_text(press("Alt+S")));
        assert!(Os::MacOs.types_text(press("Alt+Shift+2")));
        assert!(!Os::Linux.types_text(press("Alt+S")));
        assert!(!Os::MacOs.types_text(press("Ctrl+Alt+S")));
        assert!(!Os::MacOs.types_text(press("Alt+F2")));
        assert!(Os::Windows.types_text(press("Shift+A")));
    }
}
