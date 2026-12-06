//! The macOS appearance: light or dark (`AppleInterfaceStyle`) and the accent (`AppleAccentColor`,
//! one of Apple's eight) from the user defaults, and Reduce Motion from `NSWorkspace`. Both are
//! safe to read from any thread. A change of the appearance or the accent comes as a distributed
//! notification, a change of Reduce Motion as a workspace notification.

use block2::RcBlock;
use objc2_app_kit::{NSWorkspace, NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification};
use objc2_foundation::{
    NSDistributedNotificationCenter, NSNotification, NSNotificationCenter, NSNumber,
    NSOperationQueue, NSString, NSUserDefaults, ns_string,
};

use crate::Appearance;
use hyperbox_tokens::system::Scheme;

/// Apple's accent colors (`NSColor.controlAccentColor` in the light appearance), by the value
/// of `AppleAccentColor`; blue is the default and has no value.
fn accent(value: Option<i64>) -> [u8; 3] {
    match value {
        Some(-1) => [142, 142, 147], // graphite
        Some(0) => [255, 59, 48],    // red
        Some(1) => [255, 149, 0],    // orange
        Some(2) => [255, 204, 0],    // yellow
        Some(3) => [40, 205, 65],    // green
        Some(5) => [175, 82, 222],   // purple
        Some(6) => [255, 45, 85],    // pink
        _ => [0, 122, 255],          // blue
    }
}

/// The window background of each appearance (`NSColor.windowBackgroundColor`).
fn window(scheme: Scheme) -> [u8; 3] {
    match scheme {
        Scheme::Dark => [50, 50, 50],
        Scheme::Light => [236, 236, 236],
    }
}

fn srgb(rgb: [u8; 3]) -> [f64; 3] {
    rgb.map(|c| f64::from(c) / 255.0)
}

/// The appearance now.
/// macOS reads no files: a change comes as a notification ([`watch`]).
pub fn watched_files() -> Vec<std::path::PathBuf> {
    Vec::new()
}

pub fn read() -> Appearance {
    let defaults = NSUserDefaults::standardUserDefaults();
    let dark = defaults
        .stringForKey(ns_string!("AppleInterfaceStyle"))
        .is_some_and(|style| style.to_string() == "Dark");
    let scheme = if dark { Scheme::Dark } else { Scheme::Light };
    let accent_value = defaults
        .objectForKey(ns_string!("AppleAccentColor"))
        .and_then(|value| value.downcast::<NSNumber>().ok())
        .map(|number| number.integerValue() as i64);
    let reduce_motion = NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion();
    Appearance {
        scheme: Some(scheme),
        accent: Some(srgb(accent(accent_value))),
        neutral: Some(srgb(window(scheme))),
        motion_scale: Some(if reduce_motion { 0.0 } else { 1.0 }),
        sources: vec![
            "scheme: AppleInterfaceStyle".into(),
            "accent: AppleAccentColor".into(),
            "neutral: macOS window color".into(),
            "motion: Reduce Motion".into(),
        ],
        origin: Some("From macOS".into()),
    }
}

/// The distributed notifications that follow a change of the appearance or the accent.
const CHANGES: [&str; 2] = [
    "AppleInterfaceThemeChangedNotification",
    "AppleColorPreferencesChangedNotification",
];

/// Calls `f` on the main thread each time the appearance, the accent or Reduce Motion changes.
/// The observers stay for the life of the process.
pub fn watch(f: impl Fn() -> bool + Send + Sync + 'static) {
    let f = std::sync::Arc::new(f);
    let distributed = NSDistributedNotificationCenter::defaultCenter();
    for name in CHANGES {
        observe(&distributed, &NSString::from_str(name), f.clone());
    }
    // Reduce Motion posts no distributed notification: the workspace's own center tells apps.
    // SAFETY: an AppKit constant, valid for the life of the process.
    let reduce_motion = unsafe { NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification };
    observe(
        &NSWorkspace::sharedWorkspace().notificationCenter(),
        reduce_motion,
        f,
    );
}

fn observe(
    center: &NSNotificationCenter,
    name: &NSString,
    f: std::sync::Arc<impl Fn() -> bool + Send + Sync + 'static>,
) {
    let block = RcBlock::new(move |_notification: std::ptr::NonNull<NSNotification>| {
        f();
    });
    // SAFETY: the block captures only an `Arc` of a `Send + Sync` closure, and the main queue
    // runs it on the main thread, where Qt's event loop runs the run loop.
    let observer = unsafe {
        center.addObserverForName_object_queue_usingBlock(
            Some(name),
            None,
            Some(&NSOperationQueue::mainQueue()),
            &block,
        )
    };
    // The center removes an observer when its token goes; the watch lasts the process.
    std::mem::forget(observer);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_accent_table_has_apples_eight_colors_and_blue_by_default() {
        assert_eq!(accent(None), [0, 122, 255]);
        assert_eq!(accent(Some(4)), [0, 122, 255]);
        assert_eq!(accent(Some(-1)), [142, 142, 147]);
        assert_eq!(accent(Some(6)), [255, 45, 85]);
        assert_eq!(accent(Some(99)), [0, 122, 255]);
        assert_eq!(srgb([255, 0, 51]), [1.0, 0.0, 0.2]);
    }
}
