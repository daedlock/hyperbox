//! Desktop notifications behind one trait, [`Notifier`], so each OS has its own
//! implementation and the app's rules (who, when, one per account) stay OS-independent
//! (docs/adr/0010). On Linux: [`Freedesktop`] (org.freedesktop.Notifications, as Geary
//! uses it) or, inside a Flatpak sandbox, [`Portal`] (org.freedesktop.portal.Notification).
//! [`fake`] records calls for tests and stands in where an OS has no implementation.
//! Also the XDG Background permission. The desktop owns presentation, expiry, Do Not
//! Disturb and the token that activates the mail window after a click.

pub mod fake;
mod freedesktop;
mod portal;

use std::future::Future;
use std::sync::LazyLock;

pub use freedesktop::Freedesktop;
pub use portal::Portal;

/// The app ID: the desktop entry, the D-Bus name and the Wayland app ID. A dev profile has its
/// own (`hyperbox_core::profile`), so it runs beside an installed Hyperbox.
pub const APP_ID: &str = hyperbox_core::profile::APP_ID;
/// The installed icon's name: the release app ID, also in a dev profile, which installs no icon.
pub const ICON_NAME: &str = "email.hyperbox.Hyperbox";
/// The command-line flag for a start without a window, as start at login uses it (HB-136).
pub const BACKGROUND_FLAG: &str = "--background";
pub(crate) static ICON: LazyLock<image::RgbaImage> = LazyLock::new(|| {
    image::load_from_memory(include_bytes!("../../ui/images/hyperbox-icon@2x.png"))
        .expect("bundled app icon is a PNG")
        .to_rgba8()
});

/// One notification on one notification service. Numbers are unique only for the
/// lifetime of the service that gave them, so the id names that service too.
#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct NoticeId {
    service: String,
    number: u32,
}

impl NoticeId {
    pub fn new(service: impl Into<String>, number: u32) -> Self {
        Self {
            service: service.into(),
            number,
        }
    }

    /// The service that shows it: a D-Bus unique name, "portal" or "fake".
    pub fn service(&self) -> &str {
        &self.service
    }

    pub fn number(&self) -> u32 {
        self.number
    }
}

/// What the notification is about (the freedesktop category); the desktop picks the sound.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    /// New mail: `email.arrived`.
    MailArrived,
    /// Any other mail event (sign-in needed, not sent, still running): `email`.
    Mail,
    /// A calendar reminder or change. The spec has no calendar category: a vendor one.
    Calendar,
}

impl Category {
    pub fn freedesktop(self) -> &'static str {
        match self {
            Category::MailArrived => "email.arrived",
            Category::Mail => "email",
            Category::Calendar => "x-hyperbox.calendar",
        }
    }
}

/// The text of a notification: plain text. Each implementation escapes it as its
/// service needs. A click on the notification is its default action.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Notice<'a> {
    pub summary: &'a str,
    pub body: &'a str,
    pub category: Category,
    /// Buttons as `(action, label)`, on a service with `actions`; a press reports `action`.
    pub buttons: &'a [(&'a str, &'a str)],
}

/// What the service can do. Hyperbox needs none of it to notify.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Capabilities {
    /// A click is reported back (else a click only dismisses).
    pub actions: bool,
    /// The service reads the body as markup.
    pub body_markup: bool,
    /// Notifications stay in a list after the popup hides.
    pub persistence: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum NoticeEvent {
    /// A click: on the notification (`action` is `None`) or on one of its buttons. The token
    /// lets the window come to the front on Wayland.
    Activated {
        id: NoticeId,
        token: Option<String>,
        action: Option<String>,
    },
    /// The person or the service closed it.
    Closed(NoticeId),
    /// The service stopped; its notifications are gone.
    ServiceLost(String),
}

/// A failed call to the notification service. The text names no mail content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error(pub String);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

impl From<zbus::Error> for Error {
    fn from(e: zbus::Error) -> Self {
        Error(e.to_string())
    }
}

impl From<ashpd::Error> for Error {
    fn from(e: ashpd::Error) -> Self {
        Error(e.to_string())
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// A notification service of one OS. Show with `replaces` updates that notification in
/// place when the service still has it, else adds a new one; the result is its id.
/// Every method is cancel-safe for the caller's `select!` loop.
pub trait Notifier: Send {
    /// A short name for the debug log: "freedesktop", "portal", "fake".
    fn kind(&self) -> &'static str;
    fn capabilities(&mut self) -> impl Future<Output = Result<Capabilities>> + Send;
    fn show(
        &mut self,
        replaces: Option<&NoticeId>,
        notice: &Notice<'_>,
    ) -> impl Future<Output = Result<NoticeId>> + Send;
    /// Withdraws one of this process's notifications. An unknown id does nothing.
    fn close(&mut self, id: &NoticeId) -> impl Future<Output = Result<()>> + Send;
    /// On quit: withdraws all of them without waiting for each reply.
    fn close_all(&mut self) -> impl Future<Output = ()> + Send;
    /// The next click or close. `None`: the connection ended; connect again.
    fn next_event(&mut self) -> impl Future<Output = Option<NoticeEvent>> + Send;
}

/// The notifier for this desktop: the portal inside a Flatpak sandbox (the session's
/// notification service is not reachable there), else org.freedesktop.Notifications, which
/// every Linux desktop's notification daemon serves.
pub enum System {
    Freedesktop(Box<Freedesktop>),
    Portal(Portal),
}

pub async fn connect() -> Result<System> {
    if std::path::Path::new("/.flatpak-info").exists() || std::env::var_os("FLATPAK_ID").is_some() {
        Ok(System::Portal(Portal::connect().await?))
    } else {
        Ok(System::Freedesktop(Box::new(Freedesktop::connect().await?)))
    }
}

impl Notifier for System {
    fn kind(&self) -> &'static str {
        match self {
            System::Freedesktop(n) => n.kind(),
            System::Portal(n) => n.kind(),
        }
    }

    async fn capabilities(&mut self) -> Result<Capabilities> {
        match self {
            System::Freedesktop(n) => n.capabilities().await,
            System::Portal(n) => n.capabilities().await,
        }
    }

    async fn show(&mut self, replaces: Option<&NoticeId>, notice: &Notice<'_>) -> Result<NoticeId> {
        match self {
            System::Freedesktop(n) => n.show(replaces, notice).await,
            System::Portal(n) => n.show(replaces, notice).await,
        }
    }

    async fn close(&mut self, id: &NoticeId) -> Result<()> {
        match self {
            System::Freedesktop(n) => n.close(id).await,
            System::Portal(n) => n.close(id).await,
        }
    }

    async fn close_all(&mut self) {
        match self {
            System::Freedesktop(n) => n.close_all().await,
            System::Portal(n) => n.close_all().await,
        }
    }

    async fn next_event(&mut self) -> Option<NoticeEvent> {
        match self {
            System::Freedesktop(n) => n.next_event().await,
            System::Portal(n) => n.next_event().await,
        }
    }
}

/// `HYPERBOX_DEBUG_NOTIFY=1` prints each notification decision on stderr: why one was not
/// sent, or the id it got. Never mail content (no names, addresses or subjects).
pub fn debug_enabled() -> bool {
    static ON: LazyLock<bool> =
        LazyLock::new(|| crate::env_var_os("HYPERBOX_DEBUG_NOTIFY").is_some_and(|v| v == "1"));
    *ON
}

/// Prints one decision when [`debug_enabled`]. The message is built only then.
pub fn debug(message: impl FnOnce() -> String) {
    if debug_enabled() {
        eprintln!("hyperbox notify: {}", message());
    }
}

pub struct BackgroundPermission {
    pub background: bool,
    pub autostart: bool,
}

/// Request the desktop's actual decisions, including when the user declines autostart
/// but permits background activity. Older desktops may lack the host registry.
pub async fn request_background(autostart: bool) -> ashpd::Result<BackgroundPermission> {
    let _ = ashpd::register_host_app(APP_ID.parse()?).await;
    let mut request = ashpd::desktop::background::Background::request()
        .reason("Keep getting mail and sending from the Outbox.")
        .auto_start(autostart);
    if autostart {
        let executable = std::env::current_exe()?;
        let command = executable.to_str().ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "the executable path is not UTF-8",
            )
        })?;
        request = request.command([command, BACKGROUND_FLAG]);
    }
    let decision = request.send().await?.response()?;
    Ok(BackgroundPermission {
        background: decision.run_in_background(),
        autostart: decision.auto_start(),
    })
}
