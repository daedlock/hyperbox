//! The events Hyperbox may send, as types (docs/adr/0026). There is no event or property that is
//! a free string: each value is one of these enums, a number or a checked text, so the app cannot
//! send what the ADR and `services/telemetry/src/schema.json` do not list. A test compares every
//! event with that file.

use serde_json::{Map, Value, json};

/// A closed set of names: `as_str` gives the name that goes out, `parse` reads one (from QML).
macro_rules! names {
    ($(#[$meta:meta])* $name:ident { $($variant:ident = $text:literal),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum $name { $($variant),+ }

        impl $name {
            pub const ALL: &'static [$name] = &[$($name::$variant),+];

            pub fn as_str(self) -> &'static str {
                match self { $($name::$variant => $text),+ }
            }

            pub fn parse(text: &str) -> Option<$name> {
                match text { $($text => Some($name::$variant),)+ _ => None }
            }
        }
    };
}

names!(
    /// What a person used. Counted on the device and sent once a day.
    Feature {
        ThreadOpen = "thread_open", Reply = "reply", ReplyAll = "reply_all", Forward = "forward",
        Compose = "compose", Send = "send", UndoSend = "undo_send", ScheduleSend = "schedule_send",
        Archive = "archive", Delete = "delete", Snooze = "snooze", Move = "move", Label = "label",
        MarkRead = "mark_read",
        Star = "star",
        Spam = "spam", Swipe = "swipe", Search = "search", SearchFilter = "search_filter",
        SearchResultOpen = "search_result_open", Palette = "palette", ShortcutsSheet = "shortcuts_sheet",
        AttachmentAdd = "attachment_add", Snippet = "snippet", SignatureEdit = "signature_edit",
        CalendarOpen = "calendar_open", EventCreate = "event_create", InviteReply = "invite_reply",
        MeetLink = "meet_link", BookingSetup = "booking_setup", BookingShare = "booking_share",
        AiAsk = "ai_ask", AiActionApproved = "ai_action_approved", AiActionRejected = "ai_action_rejected",
        SettingsPage = "settings_page",
    }
);

names!(
    /// How the person reached a feature.
    Via { Click = "click", Key = "key", Palette = "palette", Menu = "menu", Gesture = "gesture" }
);

names!(
    /// A Settings page, for `settings_page`.
    Page {
        General = "general", Appearance = "appearance", Accounts = "accounts",
        Notifications = "notifications", Privacy = "privacy", Booking = "booking", Ai = "ai",
        Advanced = "advanced", About = "about", Signatures = "signatures", Compose = "compose",
    }
);

names!(
    /// The kind of an account, never its address or domain.
    Provider { Gmail = "gmail", Microsoft = "microsoft", Fastmail = "fastmail", Icloud = "icloud", Yahoo = "yahoo", Proton = "proton", Imap = "imap" }
);

names!(
    /// The contract error kind (`hyperbox_core::contract::Error`), never its text.
    ErrorKind {
        Auth = "auth", Offline = "offline", Server = "server", Rejected = "rejected",
        SendUnconfirmed = "send_unconfirmed", CursorExpired = "cursor_expired",
        NotFound = "not_found", Invalid = "invalid", Parse = "parse", Storage = "storage",
        Blocked = "blocked",
    }
);

names!(
    /// What was on show.
    Screen { Mail = "mail", Calendar = "calendar", Settings = "settings", Compose = "compose", Booking = "booking", Other = "other" }
);

names!(
    Step {
        Started = "started", ProviderChosen = "provider_chosen", SignedIn = "signed_in",
        FirstSyncDone = "first_sync_done", FirstMailOpened = "first_mail_opened",
    }
);

names!(Where { Onboarding = "onboarding", Settings = "settings" });
names!(SyncKind { Full = "full", Normal = "normal" });
names!(UpdateStep { Found = "found", Installed = "installed", Failed = "failed" });
names!(Desktop { Kde = "kde", Gnome = "gnome", Hyprland = "hyprland", Sway = "sway", Xfce = "xfce", Cinnamon = "cinnamon", Other = "other", Macos = "macos" });
names!(Session { Wayland = "wayland", X11 = "x11", Macos = "macos" });
names!(Gpu { Nvidia = "nvidia", Amd = "amd", Intel = "intel", Apple = "apple", Other = "other" });
names!(Mailbox { Under1k = "lt1k", To10k = "1k-10k", To100k = "10k-100k", Over100k = "gt100k" });
names!(Theme { Dark = "dark", Light = "light", System = "system" });
names!(Layout { Classic = "classic", Islands = "islands", Inverted = "inverted" });
names!(Os { Linux = "linux", Macos = "macos" });
names!(Arch { X86_64 = "x86_64", Aarch64 = "aarch64", Other = "other" });
names!(Install { AppImage = "appimage", Aur = "aur", Package = "package", Dmg = "dmg", Source = "source" });

impl Mailbox {
    pub fn of(messages: u64) -> Mailbox {
        match messages {
            0..1_000 => Mailbox::Under1k,
            1_000..10_000 => Mailbox::To10k,
            10_000..100_000 => Mailbox::To100k,
            _ => Mailbox::Over100k,
        }
    }
}

impl Provider {
    pub fn of(profile: hyperbox_core::contract::model::ProfileId) -> Provider {
        use hyperbox_core::contract::model::ProfileId as P;
        match profile {
            P::Google => Provider::Gmail,
            P::Microsoft => Provider::Microsoft,
            P::Fastmail => Provider::Fastmail,
            P::Icloud => Provider::Icloud,
            P::Yahoo => Provider::Yahoo,
            P::Proton => Provider::Proton,
            P::Generic => Provider::Imap,
        }
    }
}

impl ErrorKind {
    pub fn of(error: &hyperbox_core::contract::Error) -> ErrorKind {
        use hyperbox_core::contract::Error as E;
        match error {
            E::Auth(_) => ErrorKind::Auth,
            E::Offline(_) => ErrorKind::Offline,
            E::Server { .. } => ErrorKind::Server,
            E::Rejected(_) => ErrorKind::Rejected,
            E::SendUnconfirmed => ErrorKind::SendUnconfirmed,
            E::CursorExpired(_) => ErrorKind::CursorExpired,
            E::NotFound(_) => ErrorKind::NotFound,
            E::Invalid(_) => ErrorKind::Invalid,
            E::Parse(_) => ErrorKind::Parse,
            E::Storage(_) => ErrorKind::Storage,
            E::Blocked { .. } => ErrorKind::Blocked,
        }
    }
}

/// A version such as `0.3.1` or `0.3.1-beta.2`; anything else is not sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version(String);

impl Version {
    pub fn parse(text: &str) -> Option<Version> {
        let (core, pre) = text
            .split_once('-')
            .map_or((text, None), |(c, p)| (c, Some(p)));
        let parts: Vec<&str> = core.split('.').collect();
        let numbers = parts.len() == 3
            && parts
                .iter()
                .all(|p| (1..=4).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit()));
        let pre_ok = pre.is_none_or(|p| {
            (1..=20).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.')
        });
        (numbers && pre_ok).then(|| Version(text.to_owned()))
    }
}

/// A place in Hyperbox's own source (`crates/app/src/service.rs:120`), never a path on the
/// person's computer: a panic in a dependency gives none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourcePlace(String);

impl SourcePlace {
    /// From a panic's file and line: only a relative path under `crates/`.
    pub fn of(file: &str, line: u32) -> Option<SourcePlace> {
        let ok = file.starts_with("crates/")
            && file.ends_with(".rs")
            && file.len() <= 80
            && file.bytes().all(|b| {
                b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'/' || b == b'.'
            })
            && !file.contains("..")
            && line < 1_000_000;
        ok.then(|| SourcePlace(format!("{file}:{line}")))
    }
}

/// One of the app's QML files (`ListPane.qml`), by name only.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct QmlFile(String);

impl QmlFile {
    /// From a QML error's URL or path: its last part, when it is a plain QML file name.
    pub fn of(url: &str) -> Option<QmlFile> {
        let name = url.rsplit('/').next()?;
        let stem = name.strip_suffix(".qml")?;
        let ok = (1..=60).contains(&stem.len())
            && stem.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
        ok.then(|| QmlFile(name.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The facts of one start.
#[derive(Debug, Clone, PartialEq)]
pub struct Started {
    pub first_run: bool,
    pub start_ms: u64,
    pub desktop: Desktop,
    pub session: Session,
    pub scale: f64,
    pub gpu: Gpu,
}

/// The facts of one active day.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Active {
    pub accounts: Vec<Provider>,
    pub mailbox: Option<Mailbox>,
    pub theme: Option<Theme>,
    pub layout: Option<Layout>,
    pub frames_missed: Option<u64>,
    pub memory_mb: Option<u64>,
}

/// An event that goes out as it happens. The counted ones (features, sync errors, QML errors,
/// render fallbacks) go through [`crate::Count`] instead.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    AppStarted(Started),
    AppActive(Active),
    FeatureUsed {
        feature: Feature,
        via: Via,
        page: Option<Page>,
        count: u64,
    },
    OnboardingStep {
        step: Step,
        provider: Option<Provider>,
    },
    AccountAdded(Provider),
    AccountRemoved(Provider),
    SyncDone {
        provider: Provider,
        kind: SyncKind,
        ms: u64,
    },
    SyncError {
        provider: Provider,
        kind: ErrorKind,
        count: u64,
    },
    /// `kind` when the engine gave one: an Outbox failure gives only a text, which stays home.
    SendFailed {
        provider: Provider,
        kind: Option<ErrorKind>,
    },
    Crash {
        ran_s: Option<u64>,
        screen: Option<Screen>,
        panic_at: Option<SourcePlace>,
    },
    Hang {
        seconds: u64,
        screen: Option<Screen>,
    },
    QmlError {
        file: QmlFile,
        line: u32,
        count: u64,
    },
    RenderFallback {
        count: u64,
    },
    Update {
        step: UpdateStep,
        to_version: Option<Version>,
    },
    AnalyticsDisabled {
        place: Where,
        days: u64,
    },
    AnalyticsEnabled {
        place: Where,
    },
}

impl Event {
    pub fn name(&self) -> &'static str {
        match self {
            Event::AppStarted(_) => "app_started",
            Event::AppActive(_) => "app_active",
            Event::FeatureUsed { .. } => "feature_used",
            Event::OnboardingStep { .. } => "onboarding_step",
            Event::AccountAdded(_) => "account_added",
            Event::AccountRemoved(_) => "account_removed",
            Event::SyncDone { .. } => "sync_done",
            Event::SyncError { .. } => "sync_error",
            Event::SendFailed { .. } => "send_failed",
            Event::Crash { .. } => "crash",
            Event::Hang { .. } => "hang",
            Event::QmlError { .. } => "qml_error",
            Event::RenderFallback { .. } => "render_fallback",
            Event::Update { .. } => "update",
            Event::AnalyticsDisabled { .. } => "analytics_disabled",
            Event::AnalyticsEnabled { .. } => "analytics_enabled",
        }
    }

    pub fn props(&self) -> Map<String, Value> {
        let mut p = Map::new();
        let mut put = |key: &str, value: Value| {
            p.insert(key.to_owned(), value);
        };
        match self {
            Event::AppStarted(s) => {
                put("first_run", json!(s.first_run));
                put("start_ms", json!(s.start_ms));
                put("desktop", json!(s.desktop.as_str()));
                put("session", json!(s.session.as_str()));
                put(
                    "scale",
                    json!((s.scale.clamp(0.5, 8.0) * 100.0).round() / 100.0),
                );
                put("gpu", json!(s.gpu.as_str()));
            }
            Event::AppActive(a) => {
                for provider in Provider::ALL {
                    let n = a.accounts.iter().filter(|p| *p == provider).count();
                    put(&format!("accounts_{}", provider.as_str()), json!(n));
                }
                if let Some(m) = a.mailbox {
                    put("mailbox", json!(m.as_str()));
                }
                if let Some(t) = a.theme {
                    put("theme", json!(t.as_str()));
                }
                if let Some(l) = a.layout {
                    put("layout", json!(l.as_str()));
                }
                if let Some(f) = a.frames_missed {
                    put("frames_missed", json!(f));
                }
                if let Some(m) = a.memory_mb {
                    put("memory_mb", json!(m / 50 * 50));
                }
            }
            Event::FeatureUsed {
                feature,
                via,
                page,
                count,
            } => {
                put("feature", json!(feature.as_str()));
                put("via", json!(via.as_str()));
                if let Some(page) = page {
                    put("page", json!(page.as_str()));
                }
                put("count", json!(count));
            }
            Event::OnboardingStep { step, provider } => {
                put("step", json!(step.as_str()));
                if let Some(provider) = provider {
                    put("provider", json!(provider.as_str()));
                }
            }
            Event::AccountAdded(provider) | Event::AccountRemoved(provider) => {
                put("provider", json!(provider.as_str()));
            }
            Event::SyncDone { provider, kind, ms } => {
                put("provider", json!(provider.as_str()));
                put("kind", json!(kind.as_str()));
                put("ms", json!(ms));
            }
            Event::SyncError {
                provider,
                kind,
                count,
            } => {
                put("provider", json!(provider.as_str()));
                put("kind", json!(kind.as_str()));
                put("count", json!(count));
            }
            Event::SendFailed { provider, kind } => {
                put("provider", json!(provider.as_str()));
                if let Some(kind) = kind {
                    put("kind", json!(kind.as_str()));
                }
            }
            Event::Crash {
                ran_s,
                screen,
                panic_at,
            } => {
                if let Some(s) = ran_s {
                    put("ran_s", json!(s));
                }
                if let Some(screen) = screen {
                    put("screen", json!(screen.as_str()));
                }
                if let Some(place) = panic_at {
                    put("panic_at", json!(place.0));
                }
            }
            Event::Hang { seconds, screen } => {
                put("seconds", json!(seconds));
                if let Some(screen) = screen {
                    put("screen", json!(screen.as_str()));
                }
            }
            Event::QmlError { file, line, count } => {
                put("file", json!(file.0));
                put("line", json!(line));
                put("count", json!(count));
            }
            Event::RenderFallback { count } => put("count", json!(count)),
            Event::Update { step, to_version } => {
                put("step", json!(step.as_str()));
                if let Some(v) = to_version {
                    put("to_version", json!(v.0));
                }
            }
            Event::AnalyticsDisabled { place, days } => {
                put("where", json!(place.as_str()));
                put("days", json!(days));
            }
            Event::AnalyticsEnabled { place } => put("where", json!(place.as_str())),
        }
        p
    }
}

/// The properties on every event of this install.
#[derive(Debug, Clone, PartialEq)]
pub struct Common {
    pub version: Option<Version>,
    pub os: Os,
    pub os_version: Option<String>,
    pub arch: Arch,
    pub install: Install,
}

impl Common {
    pub fn props(&self) -> Map<String, Value> {
        let mut p = Map::new();
        if let Some(v) = &self.version {
            p.insert("version".into(), json!(v.0));
        }
        p.insert("os".into(), json!(self.os.as_str()));
        // A short system version such as `6.18` or `15.2`; anything longer or stranger stays home.
        if let Some(v) = self.os_version.as_deref().filter(|v| {
            (1..=32).contains(&v.len())
                && v.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        }) {
            p.insert("os_version".into(), json!(v));
        }
        p.insert("arch".into(), json!(self.arch.as_str()));
        p.insert("install".into(), json!(self.install.as_str()));
        p
    }
}
