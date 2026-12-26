//! The person's own Messages while they leave, read as the reader shows a message: the app shows
//! one under its pending id (`outbox::pending_id`), and its page comes from `html` and `bodyAsText`
//! as any card's. A preview is never in `json` or the thread cache, so a thread read again never
//! brings back a Message that was taken back.

use super::*;
use crate::outbox::pending_id;
use hyperbox_sync::OutboxId;

/// Previews kept at most: as many as the engine keeps (`Engine::outbox_preview`), so a card that
/// never lets its preview go cannot make the reader grow.
const PREVIEWS: usize = 32;

/// The previews a reader holds: their bodies, by pending id, and the asks on their way.
#[derive(Default)]
pub(super) struct Previews {
    bodies: HashMap<i64, Arc<MessageBody>>,
    /// The pending ids of `bodies`, oldest first.
    order: VecDeque<i64>,
    /// The newest ask for each preview on its way: the answer to an older or forgotten one is of
    /// no use.
    asks: HashMap<i64, u64>,
    next_ask: u64,
}

impl Previews {
    pub(super) fn bodies(&self) -> &HashMap<i64, Arc<MessageBody>> {
        &self.bodies
    }

    pub(super) fn body(&self, pending: i64) -> Option<&Arc<MessageBody>> {
        self.bodies.get(&pending)
    }

    /// The preview of `pending` is on its way.
    pub(super) fn coming(&self, pending: i64) -> bool {
        self.asks.contains_key(&pending)
    }

    fn ask(&mut self, pending: i64) -> u64 {
        self.next_ask += 1;
        self.asks.insert(pending, self.next_ask);
        self.next_ask
    }

    /// The answer to `ask` came: false when it is of no use.
    fn answered(&mut self, pending: i64, ask: u64) -> bool {
        if self.asks.get(&pending) != Some(&ask) {
            return false;
        }
        self.asks.remove(&pending);
        true
    }

    /// Keeps the body of `pending`. True when the oldest preview went to make room.
    fn keep(&mut self, pending: i64, body: MessageBody) -> bool {
        // An Outbox Message's preview never changes: a body kept already stays, with its pages.
        if self.bodies.contains_key(&pending) {
            return false;
        }
        self.bodies.insert(pending, Arc::new(body));
        self.order.push_back(pending);
        if self.order.len() <= PREVIEWS {
            return false;
        }
        if let Some(oldest) = self.order.pop_front() {
            self.bodies.remove(&oldest);
        }
        true
    }

    /// Drops the preview of `pending` and the ask on its way: true when a body went.
    fn forget(&mut self, pending: i64) -> bool {
        self.asks.remove(&pending);
        self.order.retain(|&id| id != pending);
        self.bodies.remove(&pending).is_some()
    }
}

impl qobject::ThreadReader {
    pub(super) fn preview_outbox(mut self: Pin<&mut Self>, outbox: f64) {
        let Some(outbox) = outbox_of(outbox) else {
            return;
        };
        let ask = self.as_mut().rust_mut().previews.ask(pending_id(outbox));
        let qt = self.qt_thread();
        let s = service();
        s.spawn(async move {
            // The JSON is made here, off the GUI thread: the view of a long message is large.
            let answer = preview(s, outbox)
                .await
                .map_err(|e| json!({ "outbox": outbox.0, "error": e.to_string() }).to_string());
            let _ = qt.queue(move |reader| reader.previewed(outbox, ask, answer));
        });
    }

    /// The answer to the ask `ask` for the preview of `outbox`: the body, and the JSON of
    /// `outboxPreviewed`, or the JSON of its error.
    fn previewed(
        mut self: Pin<&mut Self>,
        outbox: OutboxId,
        ask: u64,
        answer: std::result::Result<(MessageBody, String), String>,
    ) {
        let pending = pending_id(outbox);
        let (json, came) = {
            let mut rust = self.as_mut().rust_mut();
            // Forgotten, or asked for again since.
            if !rust.previews.answered(pending, ask) {
                return;
            }
            match answer {
                Ok((body, json)) => {
                    if rust.previews.keep(pending, body) {
                        rust.retain_pending_pages();
                    }
                    (json, true)
                }
                Err(json) => (json, false),
            }
        };
        self.as_mut().awaited_pages(pending, came);
        self.outbox_previewed(outbox.0 as f64, QString::from(json.as_str()));
    }

    pub(super) fn forget_preview(mut self: Pin<&mut Self>, outbox: f64) {
        let Some(outbox) = outbox_of(outbox) else {
            return;
        };
        let pending = pending_id(outbox);
        {
            let mut rust = self.as_mut().rust_mut();
            if rust.previews.forget(pending) {
                rust.retain_pending_pages();
            }
        }
        self.as_mut().awaited_pages(pending, false);
        service().engine.forget_preview(outbox);
    }
}

/// An Outbox id from QML: 1 and up.
fn outbox_of(outbox: f64) -> Option<OutboxId> {
    (outbox >= 1.0).then_some(OutboxId(outbox as i64))
}

/// The body of the Outbox Message `outbox`, and the JSON of `outboxPreviewed`.
async fn preview(s: &Service, outbox: OutboxId) -> Result<(MessageBody, String), Error> {
    let preview = s.engine.outbox_preview(outbox).await?;
    let account = s
        .account(preview.meta.account)
        .ok_or_else(|| Error::NotFound("the account of the message".into()))?;
    let own = crate::compose::sender::own_addresses(&s.accounts());
    let own: Vec<&str> = own.iter().map(String::as_str).collect();
    let json = json!({
        "outbox": outbox.0,
        "pendingId": pending_id(outbox),
        "messageId": preview.meta.message_id.as_deref().unwrap_or_default(),
        "thread": preview.thread.map_or(-1, |thread| thread.0),
        "view": view::pending_view(outbox, &preview, &account, &own),
    });
    Ok((preview.body, json.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(text: &str) -> MessageBody {
        MessageBody {
            smime: None,
            text: Some(text.into()),
            html: None,
            missing: false,
        }
    }

    /// Only the newest ask's answer counts, and none after a forget.
    #[test]
    fn a_preview_takes_the_answer_to_its_newest_ask() {
        let mut previews = Previews::default();
        let first = previews.ask(-2);
        let second = previews.ask(-2);
        assert!(previews.coming(-2));
        assert!(!previews.answered(-2, first), "asked again since");
        assert!(previews.answered(-2, second));
        assert!(!previews.coming(-2), "answered");
        assert!(!previews.answered(-2, second), "once");

        let ask = previews.ask(-3);
        previews.forget(-3);
        assert!(!previews.coming(-3));
        assert!(!previews.answered(-3, ask), "forgotten");
    }

    /// A body kept stays as it is, with its pages, and the reader keeps the newest previews only.
    #[test]
    fn the_reader_keeps_the_newest_previews() {
        let mut previews = Previews::default();
        assert!(!previews.keep(-2, body("Booked the car.")));
        let kept = Arc::clone(previews.body(-2).unwrap());
        assert!(!previews.keep(-2, body("Booked the car.")));
        assert!(
            Arc::ptr_eq(&kept, previews.body(-2).unwrap()),
            "the same body: its pages are keyed by it"
        );

        let last = PREVIEWS as i64 + 1;
        for pending in 3..=last {
            assert!(!previews.keep(-pending, body("A reply.")), "{pending}");
        }
        assert_eq!(previews.bodies().len(), PREVIEWS);
        assert!(
            previews.keep(-(last + 1), body("One more.")),
            "the oldest goes"
        );
        assert!(previews.body(-2).is_none());
        assert_eq!(previews.bodies().len(), PREVIEWS);

        assert!(previews.forget(-3));
        assert!(!previews.forget(-3), "once");
        assert!(previews.body(-3).is_none());
        assert_eq!(previews.bodies().len(), PREVIEWS - 1);
    }
}
