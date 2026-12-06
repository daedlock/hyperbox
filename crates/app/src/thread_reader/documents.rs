//! Only visible reader cards request a rendered page. Share one CPU job per message and
//! choice. The body Arc identifies its local revision, including on a cached thread revisit.
use super::*;
use tokio::sync::oneshot::error::TryRecvError;

#[derive(Clone, PartialEq, Eq)]
enum Format {
    Html {
        images: bool,
        look: QString,
        themed: bool,
    },
    Text,
}

impl Format {
    /// The document, and for a page whether the mail has a design to show as sent.
    fn render(&self, body: &MessageBody) -> (QString, bool) {
        let raw = body.html.as_deref().unwrap_or_default();
        match self {
            Self::Html {
                images,
                look,
                themed,
            } => {
                let page = html::message_page(body, *images, &look.to_string(), *themed);
                (QString::from(page.html.as_str()), page.designed)
            }
            Self::Text => {
                if let Some(text) = body.text.as_deref().filter(|t| !t.trim().is_empty()) {
                    return (QString::from(text), false);
                }
                (
                    QString::from(hyperbox_store::html_to_plain(raw).trim()),
                    false,
                )
            }
        }
    }
}

#[derive(Clone)]
struct Key {
    message: i64,
    source: Weak<MessageBody>,
    format: Format,
}

impl Key {
    fn matches(&self, other: &Self) -> bool {
        self.message == other.message
            && self.source.ptr_eq(&other.source)
            && self.format == other.format
    }
}

pub(super) struct Documents {
    pages: VecDeque<(Key, QString)>,
    // Whether each message whose page was made has a design to show as sent (`hasDesign`).
    designed: HashMap<i64, bool>,
    // A new request for the same card cancels its older theme or image permission.
    pending: HashMap<(i64, bool), (Key, tokio::sync::oneshot::Sender<()>)>,
    slots: Arc<tokio::sync::Semaphore>,
}

impl Default for Documents {
    fn default() -> Self {
        Self {
            pages: VecDeque::new(),
            designed: HashMap::new(),
            pending: HashMap::new(),
            slots: Arc::new(tokio::sync::Semaphore::new(2)),
        }
    }
}

impl Documents {
    /// Keeps the pending pages whose body is still in one of `parts` (the shown thread's, and the
    /// threads read ahead: a page prepared before its thread opens is not cancelled when another
    /// thread shows).
    pub(super) fn retain_pending<'a>(
        &mut self,
        parts: impl Iterator<Item = &'a HashMap<i64, Arc<MessageBody>>> + Clone,
    ) {
        self.pending.retain(|(id, _), (key, _)| {
            parts.clone().any(|parts| {
                parts
                    .get(id)
                    .is_some_and(|body| key.source.ptr_eq(&Arc::downgrade(body)))
            })
        });
    }

    fn take_cached(&mut self, key: &Key) -> Option<QString> {
        let index = self
            .pages
            .iter()
            .position(|(cached, _)| cached.matches(key))?;
        let page = self.pages.remove(index)?;
        let document = page.1.clone();
        self.pages.push_back(page);
        Some(document)
    }

    fn remember(&mut self, key: Key, document: &QString) {
        const MAX_UNITS: isize = 4 * 1024 * 1024;
        if document.len() > MAX_UNITS || document.is_empty() {
            // A large page still goes directly to its card, once. Keep it out of the cache.
            return;
        }
        self.pages
            .retain(|(cached, _)| cached.source.strong_count() > 0);
        let mut units =
            self.pages.iter().map(|(_, page)| page.len()).sum::<isize>() + document.len();
        while units > MAX_UNITS || self.pages.len() >= 16 {
            units -= self.pages.pop_front().unwrap().1.len();
        }
        self.pages.push_back((key, document.clone()));
    }
}

impl qobject::ThreadReader {
    pub(super) fn body_as_text(self: Pin<&mut Self>, message: f64) -> QString {
        self.document(message as i64, Format::Text)
    }

    pub(super) fn has_design(&self, message: f64) -> bool {
        self.documents
            .designed
            .get(&(message as i64))
            .copied()
            .unwrap_or(false)
    }

    pub(super) fn html(
        self: Pin<&mut Self>,
        message: f64,
        images: bool,
        look: &QString,
        themed: bool,
    ) -> QString {
        self.document(
            message as i64,
            Format::Html {
                images,
                look: look.clone(),
                themed,
            },
        )
    }

    fn document(mut self: Pin<&mut Self>, message: i64, format: Format) -> QString {
        // The shown thread's message, or one of a thread read ahead: its page is prepared before
        // the thread opens.
        let Some(body) = self
            .html
            .get(&message)
            .or_else(|| self.cache.iter().find_map(|read| read.html.get(&message)))
        else {
            return QString::default();
        };
        let key = Key {
            message,
            source: Arc::downgrade(body),
            format,
        };
        let slot = (message, matches!(key.format, Format::Text));
        let qt = self.qt_thread();
        let mut rust = self.as_mut().rust_mut();
        let docs = &mut rust.documents;
        if let Some(cached) = docs.take_cached(&key) {
            docs.pending.remove(&slot);
            return cached;
        }
        if docs
            .pending
            .get(&slot)
            .is_some_and(|(pending, _)| key.matches(pending))
        {
            return QString::default();
        }
        let (cancel, mut cancelled) = tokio::sync::oneshot::channel();
        docs.pending.insert(slot, (key.clone(), cancel));
        let slots = Arc::clone(&docs.slots);
        service().spawn(async move {
            let permit = tokio::select! {
                biased;
                _ = &mut cancelled => return,
                permit = slots.acquire_owned() => permit.expect("document semaphore is never closed"),
            };
            let Some(body) = key.source.upgrade() else { return };
            let format = key.format.clone();
            let work = tokio::task::spawn_blocking(move || {
                let _permit = permit;
                format.render(&body)
            });
            let (document, designed) = tokio::select! {
                biased;
                _ = &mut cancelled => return,
                result = work => result.unwrap_or_default(),
            };
            let _ = qt.queue(move |mut reader| {
                // The Qt event queue can lag behind a grant revocation or thread change.
                if !matches!(cancelled.try_recv(), Err(TryRecvError::Empty)) {
                    return;
                }
                {
                    let mut rust = reader.as_mut().rust_mut();
                    rust.documents.pending.remove(&slot);
                    rust.documents.remember(key.clone(), &document);
                    if matches!(key.format, Format::Html { .. }) {
                        rust.documents.designed.insert(message, designed);
                    }
                }
                match key.format {
                    Format::Html { images, look, themed } => {
                        reader.as_mut().html_ready(message as f64, images, look, themed, document)
                    }
                    Format::Text => reader.as_mut().text_ready(message as f64, document),
                }
            });
        });
        QString::default()
    }
}
