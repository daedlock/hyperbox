//! Shares one avatar resolver between the list and the reader. QML receives only local PNG data.

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qproperty(f64, account_id, cxx_name = "accountId")]
        #[qproperty(QString, email)]
        #[qproperty(bool, company_logos, cxx_name = "companyLogos")]
        #[qproperty(bool, gravatar)]
        #[qproperty(QString, faces)]
        #[qproperty(QString, source, READ, NOTIFY)]
        type SenderPhoto = super::SenderPhotoRust;
    }

    impl cxx_qt::Initialize for SenderPhoto {}
    impl cxx_qt::Threading for SenderPhoto {}
}

use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine;
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use hyperbox_avatars::{DesktopContacts, FaceStyle, Policy, Resolver};
use hyperbox_core::contract::model::AccountId;
use hyperbox_sync::AccountState;
use tokio::sync::{OnceCell, oneshot};

use crate::service::service;

pub(crate) fn logo_dev_token() -> Option<String> {
    let key = include_str!(concat!(env!("OUT_DIR"), "/logo-key"));
    (!key.is_empty()).then(|| key.to_owned())
}

// The process opens one profile. Creation and all disk and desktop contact access run off the GUI.
static RESOLVER: OnceCell<Resolver> = OnceCell::const_new();
// The demo can become a real profile in the same process, so it has its own.
static DEMO_RESOLVER: OnceCell<Resolver> = OnceCell::const_new();

/// Where the photos come from.
enum Photos {
    Profile {
        data: &'static Path,
        offline: bool,
    },
    /// Drawn faces only, in a temporary folder: the demo's senders are not real people, and the
    /// person's address book stays out of it.
    Demo(PathBuf),
}

async fn resolver(photos: Photos) -> std::io::Result<&'static Resolver> {
    let cell = match photos {
        Photos::Profile { .. } => &RESOLVER,
        Photos::Demo(_) => &DEMO_RESOLVER,
    };
    cell.get_or_try_init(|| async move {
        tokio::task::spawn_blocking(move || match photos {
            Photos::Profile { data, .. } => Resolver::new(
                &data.join("cache/avatars"),
                Arc::new(DesktopContacts),
                logo_dev_token(),
            ),
            Photos::Demo(dir) => Resolver::new(&dir.join("senders"), Arc::new(()), None),
        })
        .await
        .map_err(std::io::Error::other)?
    })
    .await
}

#[derive(PartialEq, Eq)]
struct PhotoKey {
    account: String,
    email: String,
    company_logos: bool,
    gravatar: bool,
    faces: Option<FaceStyle>,
}

// Qt implicitly shares the QString. A small working set skips disk and PNG encoding when
// opening a thread that was just visible in the list. The crate owns the durable cache.
struct RecentPhoto {
    key: PhotoKey,
    url: QString,
    expires: Instant,
}

thread_local! {
    static RECENT: RefCell<VecDeque<RecentPhoto>> = const { RefCell::new(VecDeque::new()) };
}

impl RecentPhoto {
    fn get(key: &PhotoKey) -> Option<QString> {
        RECENT.with_borrow(|photos| {
            photos
                .iter()
                .rev()
                .find(|p| p.key == *key && p.expires > Instant::now())
                .map(|p| p.url.clone())
        })
    }

    fn remember(key: PhotoKey, url: QString) {
        RECENT.with_borrow_mut(|photos| {
            photos.retain(|p| p.key != key && p.expires > Instant::now());
            if photos.len() == 96 {
                photos.pop_front();
            }
            photos.push_back(Self {
                key,
                url,
                expires: Instant::now() + Duration::from_secs(300),
            });
        });
    }
}

#[derive(Default)]
pub struct SenderPhotoRust {
    account_id: f64,
    email: QString,
    company_logos: bool,
    gravatar: bool,
    faces: QString,
    source: QString,
    pending: bool,
    generation: u64,
    cancel: Option<oneshot::Sender<()>>,
}

impl cxx_qt::Initialize for qobject::SenderPhoto {
    fn initialize(mut self: Pin<&mut Self>) {
        self.as_mut()
            .on_account_id_changed(Self::invalidate)
            .release();
        self.as_mut().on_email_changed(Self::invalidate).release();
        self.as_mut()
            .on_company_logos_changed(Self::invalidate)
            .release();
        self.as_mut()
            .on_gravatar_changed(Self::invalidate)
            .release();
        self.on_faces_changed(Self::invalidate).release();
    }
}

impl qobject::SenderPhoto {
    fn invalidate(mut self: Pin<&mut Self>) {
        self.as_mut().rust_mut().generation += 1;
        self.as_mut().rust_mut().cancel.take();
        self.as_mut().show(QString::default());
        // QML can rebind the account, address and photo settings in the same event.
        if !self.pending {
            self.as_mut().rust_mut().pending = true;
            let _ = self.qt_thread().queue(Self::load);
        }
    }

    fn show(mut self: Pin<&mut Self>, source: QString) {
        if self.source != source {
            self.as_mut().rust_mut().source = source;
            self.source_changed();
        }
    }

    fn load(mut self: Pin<&mut Self>) {
        self.as_mut().rust_mut().pending = false;
        let email = self.email.to_string();
        if self.account_id <= 0.0 || email.is_empty() {
            return;
        }
        let s = service();
        let faces = FaceStyle::parse(&self.faces.to_string());
        let photos = match s.avatar_profile() {
            Some((data, offline)) => Photos::Profile { data, offline },
            None if s.is_demo() && faces.is_some() => Photos::Demo(s.avatar_dir()),
            None => return,
        };
        let demo = matches!(photos, Photos::Demo(_));
        let offline = matches!(photos, Photos::Profile { offline: true, .. });
        let id = AccountId(self.account_id as i64);
        let Some(account) = s.account(id) else { return };
        let key = PhotoKey {
            account: account.address,
            email,
            company_logos: self.company_logos && !demo,
            gravatar: self.gravatar && !demo,
            faces,
        };
        if let Some(source) = RecentPhoto::get(&key) {
            self.show(source);
            return;
        }

        let generation = self.generation;
        let qt = self.qt_thread();
        let (cancel, cancelled) = oneshot::channel();
        self.rust_mut().cancel = Some(cancel);
        s.spawn(async move {
            let work = async {
                let policy = Policy {
                    logos: key.company_logos,
                    gravatar: key.gravatar,
                    faces: key.faces,
                    offline: offline
                        || matches!(s.engine.states().get(&id), Some(AccountState::Offline(_))),
                };
                let png = resolver(photos)
                    .await
                    .ok()?
                    .resolve(&key.account, &key.email, policy)
                    .await
                    .ok()??;
                let encoded = base64::engine::general_purpose::STANDARD.encode(png);
                Some(format!("data:image/png;base64,{encoded}"))
            };
            let source =
                tokio::select! { biased; _ = cancelled => return, source = work => source };
            if let Some(source) = source {
                let _ = qt.queue(move |photo| {
                    if photo.generation == generation {
                        let url = QString::from(source.as_str());
                        RecentPhoto::remember(key, url.clone());
                        photo.show(url);
                    }
                });
            }
        });
    }
}
