//! `KeymapEngine`: the keymap (`hyperbox-keymap`) for QML. QML reads it through the `Keymap`
//! singleton (`qml/foundation/Keymap.qml`), which parses `table` once per change; the app keeps
//! `saved` in its settings and gives it back with `load` at start.

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }
    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        /// Every action's keys, as JSON (`hyperbox_keymap::table_json`).
        #[qproperty(QString, table, READ, NOTIFY)]
        /// The person's own keys, as the app saves them: empty for none.
        #[qproperty(QString, saved, READ, NOTIFY)]
        type KeymapEngine = super::KeymapEngineRust;

        /// The person's saved keys, on a system that draws the menu bar or not. Entries that do
        /// not work any more are left out and listed in the table's `problems`.
        #[qinvokable]
        fn load(self: Pin<&mut KeymapEngine>, native_menu_bar: bool, saved: &QString);
        /// Gives `action` a key of the person's own (portable text, `Ctrl+Shift+L` or `G,I`).
        /// With `replace`, a key of the person's own that blocks it goes. The answer is JSON:
        /// `{ ok }` or `{ ok: false, reason, clashes }`.
        #[qinvokable]
        fn add(
            self: Pin<&mut KeymapEngine>,
            action: &QString,
            keys: &QString,
            replace: bool,
        ) -> QString;
        /// Takes a key of the person's own from `action`: the same JSON answer.
        #[qinvokable]
        fn remove(self: Pin<&mut KeymapEngine>, action: &QString, keys: &QString) -> QString;
        /// Everything `keys` would clash with if `action` had it, shadows too, the worst first:
        /// a JSON list (empty for a key that is no key).
        #[qinvokable]
        fn clashes(self: &KeymapEngine, action: &QString, keys: &QString) -> QString;
        /// Takes every key of the person's own from `action`.
        #[qinvokable]
        fn reset(self: Pin<&mut KeymapEngine>, action: &QString);
        /// Takes every key of the person's own.
        #[qinvokable]
        #[cxx_name = "resetAll"]
        fn reset_all(self: Pin<&mut KeymapEngine>);
        /// A key event (`event.key`, `event.modifiers`) is one of `action`'s one-step keys.
        #[qinvokable]
        fn matches(self: &KeymapEngine, action: &QString, key: i32, modifiers: i32) -> bool;
    }
}

use std::pin::Pin;

use cxx_qt::CxxQtType;
use cxx_qt_lib::QString;
use hyperbox_keymap::{Keymap, Os, Sequence, System, refusal_json, table_json};

pub struct KeymapEngineRust {
    map: Keymap,
    table: QString,
    saved: QString,
}

impl Default for KeymapEngineRust {
    fn default() -> Self {
        let map = Keymap::new(System {
            os: Os::current(),
            native_menu_bar: false,
        });
        Self {
            table: QString::from(&table_json(&map)),
            saved: QString::default(),
            map,
        }
    }
}

impl qobject::KeymapEngine {
    fn load(mut self: Pin<&mut Self>, native_menu_bar: bool, saved: &QString) {
        let map = Keymap::load(
            System {
                os: Os::current(),
                native_menu_bar,
            },
            &saved.to_string(),
        );
        // What was just read is what the app has saved: no `savedChanged`, so a load never
        // writes the settings (a text that did not read stays until the person changes a key).
        let normal = QString::from(&map.saved());
        let mut rust = self.as_mut().rust_mut();
        rust.map = map;
        rust.saved = normal;
        self.publish();
    }

    fn add(mut self: Pin<&mut Self>, action: &QString, keys: &QString, replace: bool) -> QString {
        let result =
            self.as_mut()
                .rust_mut()
                .map
                .add(&action.to_string(), &keys.to_string(), replace);
        if result.is_ok() {
            self.publish();
        }
        QString::from(&refusal_json(&result))
    }

    fn remove(mut self: Pin<&mut Self>, action: &QString, keys: &QString) -> QString {
        let result = self
            .as_mut()
            .rust_mut()
            .map
            .remove(&action.to_string(), &keys.to_string());
        if result.is_ok() {
            self.publish();
        }
        QString::from(&refusal_json(&result))
    }

    fn clashes(&self, action: &QString, keys: &QString) -> QString {
        let found = match Sequence::parse(&keys.to_string()) {
            Ok(keys) => self.rust().map.clashes(&action.to_string(), &keys),
            Err(_) => Vec::new(),
        };
        QString::from(&serde_json::to_string(&found).expect("clashes serialize"))
    }

    fn reset(mut self: Pin<&mut Self>, action: &QString) {
        self.as_mut().rust_mut().map.reset(&action.to_string());
        self.publish();
    }

    fn reset_all(mut self: Pin<&mut Self>) {
        self.as_mut().rust_mut().map.reset_all();
        self.publish();
    }

    fn matches(&self, action: &QString, key: i32, modifiers: i32) -> bool {
        self.rust().map.matches(&action.to_string(), key, modifiers)
    }

    /// Sends the new table and saved form to QML, each only when it changed.
    fn publish(mut self: Pin<&mut Self>) {
        let table = QString::from(&table_json(&self.rust().map));
        if table != self.rust().table {
            self.as_mut().rust_mut().table = table;
            self.as_mut().table_changed();
        }
        let saved = QString::from(&self.rust().map.saved());
        if saved != self.rust().saved {
            self.as_mut().rust_mut().saved = saved;
            self.as_mut().saved_changed();
        }
    }
}
