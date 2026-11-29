# 0010: Desktop notifications behind a Notifier trait

Date: 2026-11-12. Status: proposed. Task: notifications fix (owner: "notifications dont work"). Extends HB-067 and 0009.

## Context
HB-067 called org.freedesktop.Notifications directly from the app's delivery code. The owner wants one Rust trait so each OS has its own implementation, and the Linux one to use the standard service as Geary does. The rules (people only, not while the window is active, one notification per account kept current, never for catch-up) must stay the same on every OS. A failed D-Bus call was dropped silently, so nobody could see why nothing showed.

## Decision
- **Trait** `hyperbox_desktop::notifications::Notifier`: `show(replaces, notice) -> NoticeId` (a `replaces` id that the service still shows is updated in place), `close(id)`, `close_all()`, `next_event()` (click with activation token, closed, service lost), `capabilities()` (actions, body markup, persistence), `kind()`. A `Notice` is plain text (summary, body, category); each implementation escapes it for its service. No Qt.
- **Linux, default**: `Freedesktop` (org.freedesktop.Notifications on the session bus), like Geary: app name "Hyperbox", app icon and `desktop-entry` hint `email.hyperbox.Hyperbox`, category `email.arrived` (new mail) or `email`, urgency normal, a `default` action for the click, `replaces_id` for the update in place, the `ActivationToken` signal for Wayland focus. Calls go to the daemon's unique name, so a restarted daemon never replaces another app's notification.
- **Portable on every distro and desktop** (owner decision): only features of the Desktop Notifications spec, each checked with `GetCapabilities` and degraded when missing: no `actions` means no click target, no `body-markup` means the body goes as plain text, the icon pixels go only with `icon-static` or `icon-multi`, and `persistence` is only reported. No GNOME or KDE extension is assumed.
- **Linux, Flatpak**: `Portal` (org.freedesktop.portal.Notification) when `/.flatpak-info` exists or `FLATPAK_ID` is set; never on a normal install. Hyperbox picks the ids (`hyperbox-N`); adding with the same id updates in place. The portal reports clicks but not closes.
- **Tests and other OSes**: `fake::Fake` records every call and a test drives clicks, closes, a lost service and failures. macOS and Windows get their own `Notifier` later; until then the app shows none there. The trait fits them as is: macOS UserNotifications (`UNUserNotificationCenter`: a request with the same identifier replaces the shown one; the delegate's response is `Activated`; removal by identifier is `close`) and Windows toasts (`ToastNotification` with the same `Tag` and `Group` replaces; `Activated` and `Dismissed` events; `ToastNotificationHistory.Remove` is `close`). `NoticeId` holds the service name and a number, which maps to an identifier or tag string.
- **Above the trait** (`crates/app/src/notifications/delivery.rs`): `Delivery<N: Notifier>` keeps the rules, the per-account grouping and the click targets. It is the same code for every notifier.
- **Errors are visible**: a failed connect (once per outage), show or close goes to stderr. `HYPERBOX_DEBUG_NOTIFY=1` prints each decision: new mail per account and why it was held back (notifications off, window active, account muted, or read/automated/from you/not in the Inbox), the id sent or updated, clicks and closes. It never prints mail content.
- **The Background portal never gates notifications**: the notifier starts on its own task when the app starts. The background request has a 30 s timeout; its answer only decides whether closing the window quits (when there is no tray).
- **Check command**: `hyperbox --test-notification` sends one "Hyperbox test" notification through the same notifier and exits. It does not open or wake a running Hyperbox.

## Consequences
- A new OS needs one `Notifier` implementation and a `connect` choice; no rule changes.
- `Delivery` tests use the fake; the D-Bus test uses a private `dbus-daemon` with a fake server.
- A Settings button for the test notification needs an artboard first (design rule); the command line check exists now.
