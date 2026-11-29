//! The XDG desktop portal's Settings interface: `org.freedesktop.appearance` (color-scheme,
//! accent-color, reduced-motion) and GNOME's `org.gnome.desktop.interface` `enable-animations`,
//! which the GNOME and GTK portal backends also serve.

use hyperbox_tokens::system::Scheme;
use zbus::blocking::{Connection, Proxy};
use zbus::zvariant::{OwnedValue, Value};

const APPEARANCE: &str = "org.freedesktop.appearance";
const GNOME_INTERFACE: &str = "org.gnome.desktop.interface";

/// The raw values the portal gave. `None`: the portal does not have the setting.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Settings {
    /// 0 no preference, 1 prefer dark, 2 prefer light.
    pub color_scheme: Option<u32>,
    /// sRGB in 0..=1; the portal sends values outside it to mean "not set".
    pub accent: Option<[f64; 3]>,
    /// 0 no preference, 1 reduced motion.
    pub reduced_motion: Option<u32>,
    pub gnome_animations: Option<bool>,
}

impl Settings {
    pub fn scheme(&self) -> Option<Scheme> {
        match self.color_scheme {
            Some(1) => Some(Scheme::Dark),
            Some(2) => Some(Scheme::Light),
            _ => None,
        }
    }

    /// 0 when the desktop asks for reduced motion, 1 when it says animations are on.
    pub fn motion_scale(&self) -> Option<f64> {
        match (self.reduced_motion, self.gnome_animations) {
            (Some(1), _) | (_, Some(false)) => Some(0.0),
            (Some(0), _) | (_, Some(true)) => Some(1.0),
            _ => None,
        }
    }

    /// Whether a `SettingChanged` signal in `namespace` can change these settings.
    pub fn watches(namespace: &str) -> bool {
        namespace == APPEARANCE || namespace == GNOME_INTERFACE
    }
}

fn proxy(connection: &Connection) -> zbus::Result<Proxy<'_>> {
    Proxy::new(
        connection,
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.Settings",
    )
}

/// Reads the settings. An error means no portal on the session bus.
pub fn read() -> zbus::Result<Settings> {
    let connection = Connection::session()?;
    let proxy = proxy(&connection)?;
    let get = |namespace: &str, key: &str| read_one(&proxy, namespace, key);
    Ok(Settings {
        color_scheme: get(APPEARANCE, "color-scheme").and_then(|v| u32::try_from(&v).ok()),
        accent: get(APPEARANCE, "accent-color").and_then(|v| accent(&v)),
        reduced_motion: get(APPEARANCE, "reduced-motion").and_then(|v| u32::try_from(&v).ok()),
        gnome_animations: get(GNOME_INTERFACE, "enable-animations")
            .and_then(|v| bool::try_from(&v).ok()),
    })
}

/// Calls `f` each time the portal reports a change to an appearance setting, until `f` returns
/// false or the bus connection ends. Blocks: run it on its own thread.
pub fn watch(mut f: impl FnMut() -> bool) -> zbus::Result<()> {
    let connection = Connection::session()?;
    let proxy = proxy(&connection)?;
    for message in proxy.receive_signal("SettingChanged")? {
        let namespace: Option<String> = message
            .body()
            .deserialize::<(String, String, OwnedValue)>()
            .ok()
            .map(|(namespace, _, _)| namespace);
        if namespace.as_deref().is_some_and(Settings::watches) && !f() {
            break;
        }
    }
    Ok(())
}

/// `ReadOne` (portal version 2 and later), else the older `Read`, which wraps the value once more.
fn read_one(proxy: &Proxy<'_>, namespace: &str, key: &str) -> Option<OwnedValue> {
    if let Ok(value) = proxy.call::<_, _, OwnedValue>("ReadOne", &(namespace, key)) {
        return Some(value);
    }
    let value: OwnedValue = proxy.call("Read", &(namespace, key)).ok()?;
    match &*value {
        Value::Value(inner) => OwnedValue::try_from(&**inner).ok(),
        _ => Some(value),
    }
}

fn accent(value: &OwnedValue) -> Option<[f64; 3]> {
    let (r, g, b) = <(f64, f64, f64)>::try_from(value.try_clone().ok()?).ok()?;
    let rgb = [r, g, b];
    rgb.iter().all(|c| (0.0..=1.0).contains(c)).then_some(rgb)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scheme_and_motion() {
        let s = |color_scheme, reduced_motion, gnome_animations| Settings {
            color_scheme,
            reduced_motion,
            gnome_animations,
            accent: None,
        };
        assert_eq!(s(Some(1), None, None).scheme(), Some(Scheme::Dark));
        assert_eq!(s(Some(2), None, None).scheme(), Some(Scheme::Light));
        assert_eq!(s(Some(0), None, None).scheme(), None);
        assert_eq!(s(None, Some(1), Some(true)).motion_scale(), Some(0.0));
        assert_eq!(s(None, None, Some(false)).motion_scale(), Some(0.0));
        assert_eq!(s(None, None, Some(true)).motion_scale(), Some(1.0));
        assert_eq!(s(None, None, None).motion_scale(), None);
        assert!(Settings::watches("org.freedesktop.appearance"));
        assert!(!Settings::watches("org.kde.kdeglobals.General"));
    }
}
