//! The XDG desktop portal's Settings interface: `org.freedesktop.appearance` (color-scheme,
//! accent-color, reduced-motion) and GNOME's `org.gnome.desktop.interface` `enable-animations`,
//! which the GNOME and GTK portal backends also serve.

use futures_util::StreamExt;
use hyperbox_tokens::system::Scheme;
use zbus::zvariant::{OwnedValue, Value};
use zbus::{Connection, Proxy};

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

async fn proxy() -> zbus::Result<Proxy<'static>> {
    Proxy::new(
        &Connection::session().await?,
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.Settings",
    )
    .await
}

/// Runs `future` on a runtime of this thread. Not `zbus::blocking`: with zbus's `tokio` feature
/// (which oo7 turns on), it starts a hidden runtime with one worker per CPU core, and each of
/// those threads keeps its own malloc arena for the life of the app.
pub(crate) fn block_on<T>(future: impl Future<Output = zbus::Result<T>>) -> zbus::Result<T> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(zbus::Error::from)?
        .block_on(future)
}

/// Reads the settings. An error means no portal on the session bus.
pub fn read() -> zbus::Result<Settings> {
    block_on(async {
        let proxy = proxy().await?;
        let get = async |namespace: &str, key: &str| read_one(&proxy, namespace, key).await;
        Ok(Settings {
            color_scheme: get(APPEARANCE, "color-scheme")
                .await
                .and_then(|v| u32::try_from(&v).ok()),
            accent: get(APPEARANCE, "accent-color")
                .await
                .and_then(|v| accent(&v)),
            reduced_motion: get(APPEARANCE, "reduced-motion")
                .await
                .and_then(|v| u32::try_from(&v).ok()),
            gnome_animations: get(GNOME_INTERFACE, "enable-animations")
                .await
                .and_then(|v| bool::try_from(&v).ok()),
        })
    })
}

/// Calls `f` each time the portal reports a change to an appearance setting, until `f` returns
/// false or the bus connection ends. Blocks: run it on its own thread.
pub fn watch(mut f: impl FnMut() -> bool) -> zbus::Result<()> {
    block_on(async {
        let proxy = proxy().await?;
        let mut signals = proxy.receive_signal("SettingChanged").await?;
        while let Some(message) = signals.next().await {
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
    })
}

/// `ReadOne` (portal version 2 and later), else the older `Read`, which wraps the value once more.
async fn read_one(proxy: &Proxy<'_>, namespace: &str, key: &str) -> Option<OwnedValue> {
    if let Ok(value) = proxy
        .call::<_, _, OwnedValue>("ReadOne", &(namespace, key))
        .await
    {
        return Some(value);
    }
    let value: OwnedValue = proxy.call("Read", &(namespace, key)).await.ok()?;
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
