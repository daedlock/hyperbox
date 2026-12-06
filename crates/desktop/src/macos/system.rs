//! What macOS allows Hyperbox, for Settings: notifications (with their banners and the Dock
//! badge), the login item and the default email app. For each one, Hyperbox can also open the
//! System Settings page where the person changes it. macOS does not tell an app whether System
//! Settings › Menu Bar hides its item, so for the menu bar Hyperbox can only open that page.
//!
//! Each reading blocks for at most a few seconds (the notification center answers on its own
//! queue): call it off the GUI thread.

use std::sync::mpsc;
use std::time::Duration;

use block2::RcBlock;
use objc2_app_kit::NSWorkspace;
use objc2_foundation::{NSBundle, NSError, NSString, NSURL};
use objc2_service_management::{SMAppService, SMAppServiceStatus};
use objc2_user_notifications::{
    UNAlertStyle, UNAuthorizationOptions, UNAuthorizationStatus, UNNotificationSetting,
    UNNotificationSettings, UNUserNotificationCenter,
};

/// The notification permission as the person sees it in System Settings › Notifications.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Notifications {
    /// macOS has not asked the person yet.
    Unasked,
    /// Allowed, with banners or alerts.
    On,
    /// Allowed, but the style is None: notifications go only to Notification Center.
    Quiet,
    /// Not allowed.
    Off,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotificationState {
    pub notifications: Notifications,
    /// Whether macOS shows the badge on the Dock icon.
    pub badge: bool,
}

/// The login item (System Settings › General › Login Items).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Login {
    Off,
    On,
    /// Registered, but macOS runs it only after the person allows it in Login Items.
    Approval,
}

/// What Hyperbox asks for: banners, their sound and the Dock badge. macOS shows a Dock badge only
/// for an app that asked for badges.
pub fn authorization_options() -> UNAuthorizationOptions {
    UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound | UNAuthorizationOptions::Badge
}

fn in_bundle() -> bool {
    NSBundle::mainBundle().bundleIdentifier().is_some()
}

/// The notification permission, or `None` outside an app bundle (a bare binary has no
/// notification center) or when the center does not answer.
pub fn notifications() -> Option<NotificationState> {
    if !in_bundle() {
        return None;
    }
    let (done, result) = mpsc::channel::<NotificationState>();
    let answered = RcBlock::new(move |settings: std::ptr::NonNull<UNNotificationSettings>| {
        // SAFETY: the center passes valid settings.
        let settings = unsafe { settings.as_ref() };
        let notifications = match settings.authorizationStatus() {
            UNAuthorizationStatus::NotDetermined => Notifications::Unasked,
            UNAuthorizationStatus::Denied => Notifications::Off,
            _ if settings.alertStyle() == UNAlertStyle::None => Notifications::Quiet,
            _ => Notifications::On,
        };
        let _ = done.send(NotificationState {
            notifications,
            badge: settings.badgeSetting() == UNNotificationSetting::Enabled,
        });
    });
    UNUserNotificationCenter::currentNotificationCenter()
        .getNotificationSettingsWithCompletionHandler(&answered);
    result.recv_timeout(Duration::from_secs(5)).ok()
}

/// Asks the person to allow notifications, and returns when they answer. macOS asks only once:
/// after that, the answer is the earlier one, and only System Settings changes it.
pub fn ask_notifications() {
    if !in_bundle() {
        return;
    }
    let (done, result) = mpsc::channel::<()>();
    let answered = RcBlock::new(
        move |_granted: objc2::runtime::Bool, _error: *mut NSError| {
            let _ = done.send(());
        },
    );
    UNUserNotificationCenter::currentNotificationCenter()
        .requestAuthorizationWithOptions_completionHandler(authorization_options(), &answered);
    // The prompt waits for the person; a long wait is still an answer to read again.
    let _ = result.recv_timeout(Duration::from_secs(600));
}

/// The login item's state; `Off` outside an app bundle.
pub fn login() -> Login {
    if !in_bundle() {
        return Login::Off;
    }
    // SAFETY: the main app service exists for every app bundle; reading its status changes nothing.
    match unsafe { SMAppService::mainAppService().status() } {
        SMAppServiceStatus::Enabled => Login::On,
        SMAppServiceStatus::RequiresApproval => Login::Approval,
        _ => Login::Off,
    }
}

/// The app that opens `mailto:` links: its name, and whether it is this app. `None` when no app
/// opens them.
pub fn mail_handler() -> Option<(String, bool)> {
    let link = NSURL::URLWithString(&NSString::from_str("mailto:"))?;
    let app = NSWorkspace::sharedWorkspace().URLForApplicationToOpenURL(&link)?;
    let name = app
        .URLByDeletingPathExtension()
        .and_then(|u| u.lastPathComponent())
        .map(|n| n.to_string())
        .unwrap_or_default();
    let ours = NSBundle::mainBundle().bundleIdentifier();
    let theirs = NSBundle::bundleWithURL(&app).and_then(|b| b.bundleIdentifier());
    Some((name, ours.is_some() && ours == theirs))
}

/// Makes this app open `mailto:` links, and returns when macOS has answered. macOS first asks
/// the person to confirm the change.
pub fn make_mail_handler() -> Result<(), String> {
    if !in_bundle() {
        return Err("Hyperbox runs outside an app bundle".into());
    }
    let (done, result) = mpsc::channel::<Option<String>>();
    let answered = RcBlock::new(move |error: *mut NSError| {
        // SAFETY: the workspace passes a valid NSError or null.
        let failure = unsafe { error.as_ref() }.map(|e| e.localizedDescription().to_string());
        let _ = done.send(failure);
    });
    let app = NSBundle::mainBundle().bundleURL();
    NSWorkspace::sharedWorkspace()
        .setDefaultApplicationAtURL_toOpenURLsWithScheme_completionHandler(
            &app,
            &NSString::from_str("mailto"),
            Some(&answered),
        );
    match result.recv_timeout(Duration::from_secs(600)) {
        Ok(None) => Ok(()),
        Ok(Some(reason)) => Err(reason),
        Err(_) => Err("macOS did not answer".into()),
    }
}

/// A System Settings page that Hyperbox opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    /// Notifications › Hyperbox.
    Notifications,
    /// General › Login Items.
    LoginItems,
    /// Menu Bar, where macOS can hide an app's item (Control Center before macOS 26).
    MenuBar,
}

/// Opens `page` in System Settings.
pub fn open_settings(page: Page) {
    let link = match page {
        Page::LoginItems => {
            // SAFETY: this only opens System Settings.
            unsafe { SMAppService::openSystemSettingsLoginItems() };
            return;
        }
        Page::Notifications => {
            let id = NSBundle::mainBundle()
                .bundleIdentifier()
                .map(|id| id.to_string())
                .unwrap_or_default();
            format!("x-apple.systempreferences:com.apple.Notifications-Settings.extension?id={id}")
        }
        Page::MenuBar => {
            "x-apple.systempreferences:com.apple.ControlCenter-Settings.extension".into()
        }
    };
    if let Some(url) = NSURL::URLWithString(&NSString::from_str(&link)) {
        NSWorkspace::sharedWorkspace().openURL(&url);
    }
}
