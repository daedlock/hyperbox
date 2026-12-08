//! `Booking`, the QML singleton of booking. The screens read
//! `snapshotJson` (the local copy and the state of the service) and send edits with `edit`,
//! which show at once and wait in the queue. Every other call is `call(op, args)`: it runs on
//! the mail runtime and answers with `answered(request, …)`; `BookingCall.qml` wraps it.

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }
    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        #[qproperty(QString, snapshot_json, READ, NOTIFY, cxx_name = "snapshotJson")]
        #[qproperty(QString, accounts_json, READ, NOTIFY, cxx_name = "accountsJson")]
        /// The computer's IANA zone, for schedules and "Share times".
        #[qproperty(QString, zone, READ, CONSTANT)]
        /// What booking links start with, without the scheme (the service's host).
        #[qproperty(QString, link_base, READ, CONSTANT, cxx_name = "linkBase")]
        type Booking = super::BookingRust;

        /// Starts `op` with `args` (JSON); the request id that `answered` names.
        #[qinvokable]
        fn call(self: Pin<&mut Booking>, op: &QString, args: &QString) -> QString;
        /// A local edit (`{ "op": "putEventType", "eventType": … }`, see `hyperbox_booking::Edit`):
        /// the copy shows it at once and the loop sends it. False when it does not read.
        #[qinvokable]
        fn edit(self: Pin<&mut Booking>, json: &QString) -> bool;
        #[qinvokable]
        #[cxx_name = "newId"]
        fn new_id(self: &Booking, prefix: &QString) -> QString;
        /// The time of `ms` (UTC milliseconds) in the IANA `zone`: "2:00 PM" or "14:00"; "" for
        /// a zone this computer does not know.
        #[qinvokable]
        #[cxx_name = "zoneClock"]
        fn zone_clock(self: &Booking, ms: f64, zone: &QString, twelve_hour: bool) -> QString;
        #[qinvokable]
        #[cxx_name = "cancelConsent"]
        fn cancel_consent(self: &Booking);
        /// Desktop notifications for bookings (Settings › Booking).
        #[qinvokable]
        #[cxx_name = "setNotify"]
        fn set_notify(self: &Booking, on: bool);
        /// Reads everything again from the service ("Retry").
        #[qinvokable]
        fn reload(self: &Booking);
        /// Reads the accounts whose calendars booking can check into `accountsJson`, with the
        /// calendars' colors on `grounds` ("canvas surface surface-hover off-hours", as `#rrggbb`).
        #[qinvokable]
        #[cxx_name = "loadAccounts"]
        fn load_accounts(self: Pin<&mut Booking>, grounds: &QString);
        /// The demo only: "on", "off", "unreachable", "reachable".
        #[qinvokable]
        #[cxx_name = "useDemo"]
        fn use_demo(self: &Booking, name: &QString);

        #[qsignal]
        fn answered(
            self: Pin<&mut Booking>,
            request: QString,
            error: QString,
            field: QString,
            code: QString,
            json: QString,
        );
        /// A Google consent for the events grant: QML opens the browser at `url`.
        #[qsignal]
        #[cxx_name = "openConsent"]
        fn open_consent(self: Pin<&mut Booking>, account: f64, url: QString);
        /// The service refused a queued edit of `target` for good; the copy shows the
        /// service's version again.
        #[qsignal]
        fn refused(self: Pin<&mut Booking>, target: QString, field: QString, message: QString);
        /// A booking change, for a toast while the window is active (the Notifier shows it
        /// while it is not). `start`: the booking's start (ISO), "" for a lost connection;
        /// `booking`: the id the toast opens.
        #[qsignal]
        fn notice(self: Pin<&mut Booking>, summary: QString, start: QString, booking: QString);
    }
    impl cxx_qt::Initialize for Booking {}
    impl cxx_qt::Threading for Booking {}
}

use std::pin::Pin;
use std::sync::Mutex;

use cxx_qt::{CxxQtThread, CxxQtType, Threading};
use cxx_qt_lib::QString;
use hyperbox_booking::Edit;
use hyperbox_booking::model::{BookingQuery, OneOff, SlotQuery, View, Webhook};
use hyperbox_core::contract::model::AccountId;
use serde_json::{Value, json};

use crate::service::booking::{Answer, Consent, Refusal, bookings, link_base, new_id, system_zone};
use crate::service::service;

#[derive(Default)]
pub struct BookingRust {
    snapshot_json: QString,
    accounts_json: QString,
    zone: QString,
    link_base: QString,
    next: u64,
}

impl cxx_qt::Initialize for qobject::Booking {
    fn initialize(mut self: Pin<&mut Self>) {
        self.as_mut().rust_mut().snapshot_json = QString::from("{}");
        self.as_mut().rust_mut().accounts_json = QString::from("[]");
        self.as_mut().rust_mut().zone = QString::from(system_zone().as_str());
        self.as_mut().rust_mut().link_base = QString::from(link_base().as_str());
        let qt = self.qt_thread();
        // The booking state is read from its file on first use: on the service thread, not
        // the GUI thread that makes this object at start.
        service().spawn(async move {
            let mut snapshots = bookings().watch();
            let mut refusals = bookings().refusals();
            let mut notices = bookings().notices();
            loop {
                let json = serde_json::to_string(&*snapshots.borrow_and_update())
                    .unwrap_or_else(|_| "{}".into());
                let sent = qt.queue(move |mut b| {
                    b.as_mut().rust_mut().snapshot_json = QString::from(json.as_str());
                    b.snapshot_json_changed();
                });
                if sent.is_err() {
                    break;
                }
                tokio::select! {
                    changed = snapshots.changed() => if changed.is_err() { break },
                    refusal = refusals.recv() => match refusal {
                        Ok((target, refusal)) => {
                            let _ = qt.queue(move |b| b.refused(
                                QString::from(target.as_str()),
                                QString::from(refusal.field.as_str()),
                                QString::from(refusal.text.as_str()),
                            ));
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                        Err(_) => {}
                    },
                    notice = notices.recv() => match notice {
                        Ok(notice) => {
                            let (id, start) = notice.booking.as_ref()
                                .map(|b| (b.id.clone(), b.start.clone()))
                                .unwrap_or_default();
                            if let Some((summary, _)) = crate::notifications::booking_notice::text(
                                &notice, &jiff::tz::TimeZone::UTC, false)
                            {
                                let _ = qt.queue(move |b| b.notice(
                                    QString::from(summary.as_str()),
                                    QString::from(start.as_str()),
                                    QString::from(id.as_str()),
                                ));
                            }
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                        Err(_) => {}
                    },
                }
            }
        });
    }
}

/// Opens the browser from the GUI thread for a Google consent.
struct QtConsent(Mutex<CxxQtThread<qobject::Booking>>);

impl Consent for QtConsent {
    fn browser(&self, account: AccountId, url: &str) {
        let url = url.to_owned();
        if let Ok(qt) = self.0.lock() {
            let _ =
                qt.queue(move |b| b.open_consent(account.0 as f64, QString::from(url.as_str())));
        }
    }
}

impl qobject::Booking {
    fn call(mut self: Pin<&mut Self>, op: &QString, args: &QString) -> QString {
        let request = {
            let mut data = self.as_mut().rust_mut();
            data.next += 1;
            format!("booking-{}", data.next)
        };
        let (op, args) = (op.to_string(), args.to_string());
        let qt = self.qt_thread();
        let consent = QtConsent(Mutex::new(self.qt_thread()));
        let id = request.clone();
        service().spawn(async move {
            let args: Value = serde_json::from_str(&args).unwrap_or(Value::Null);
            let answer = dispatch(&op, &args, &consent).await;
            let (error, field, code, json) = match answer {
                Ok(value) => (
                    String::new(),
                    String::new(),
                    String::new(),
                    value.to_string(),
                ),
                Err(r) => (r.text, r.field, r.code, String::new()),
            };
            let _ = qt.queue(move |b| {
                b.answered(
                    QString::from(id.as_str()),
                    QString::from(error.as_str()),
                    QString::from(field.as_str()),
                    QString::from(code.as_str()),
                    QString::from(json.as_str()),
                )
            });
        });
        QString::from(request.as_str())
    }

    fn edit(self: Pin<&mut Self>, json: &QString) -> bool {
        let Ok(edit) = serde_json::from_str::<Edit>(&json.to_string()) else {
            log::warn!("a booking edit was not valid");
            return false;
        };
        service().spawn(async move { bookings().edit(edit).await });
        true
    }

    fn new_id(&self, prefix: &QString) -> QString {
        QString::from(new_id(&prefix.to_string()).as_str())
    }

    fn zone_clock(&self, ms: f64, zone: &QString, twelve_hour: bool) -> QString {
        let text = jiff::tz::TimeZone::get(&zone.to_string())
            .ok()
            .zip(jiff::Timestamp::from_millisecond(ms as i64).ok())
            .map(|(tz, at)| {
                let at = at.to_zoned(tz);
                if twelve_hour {
                    at.strftime("%-I:%M %p").to_string()
                } else {
                    at.strftime("%H:%M").to_string()
                }
            })
            .unwrap_or_default();
        QString::from(text.as_str())
    }

    fn cancel_consent(&self) {
        bookings().cancel_consent();
    }

    fn set_notify(&self, on: bool) {
        service().spawn(async move {
            bookings()
                .notify
                .store(on, std::sync::atomic::Ordering::Relaxed);
        });
    }

    fn reload(&self) {
        service().spawn(async { bookings().reload().await });
    }

    fn load_accounts(self: Pin<&mut Self>, grounds: &QString) {
        let qt = self.qt_thread();
        let grounds = grounds.to_string();
        service().spawn(async move {
            let json = service().booking_accounts(&grounds).await.to_string();
            let _ = qt.queue(move |mut b| {
                b.as_mut().rust_mut().accounts_json = QString::from(json.as_str());
                b.accounts_json_changed();
            });
        });
    }

    fn use_demo(&self, name: &QString) {
        let name = name.to_string();
        service().spawn(async move { bookings().use_demo(&name).await });
    }
}

fn text(args: &Value, key: &str) -> String {
    args[key].as_str().unwrap_or("").to_owned()
}

fn parse<T: serde::de::DeserializeOwned>(value: &Value) -> Answer<T> {
    serde_json::from_value(value.clone())
        .map_err(|_| Refusal::text("Hyperbox could not read this request."))
}

fn to_json(value: impl serde::Serialize) -> Answer<Value> {
    serde_json::to_value(value).map_err(|_| Refusal::text("Hyperbox could not read the answer."))
}

/// One call of the screens. `args` is the JSON the QML sent.
async fn dispatch(op: &str, args: &Value, consent: &dyn Consent) -> Answer<Value> {
    let b = bookings();
    let account = || AccountId(args["account"].as_i64().unwrap_or(-1));
    match op {
        "slugCheck" => to_json(
            b.slug_check(&text(args, "slug"), &text(args, "name"))
                .await?,
        ),
        "setup" => to_json(b.start_setup().await?),
        "busy" => Ok(service().busy_day(&text(args, "date")).await),
        "saveSetup" => to_json(b.save_setup(parse(args)?).await?),
        "turnOn" => {
            let on = to_json(b.turn_on(consent).await?);
            crate::analytics::used(
                hyperbox_analytics::Feature::BookingSetup,
                hyperbox_analytics::Via::Settings,
            );
            on
        }
        "useTarget" => to_json(
            b.use_target(
                account(),
                &text(args, "remoteId"),
                &text(args, "name"),
                consent,
            )
            .await?,
        ),
        "setCalendars" => to_json(b.set_calendars(parse(&args["calendars"])?, consent).await?),
        "turnOff" => to_json(b.turn_off().await?),
        "recover" => to_json(b.recover(&text(args, "email")).await?),
        "recoverConfirm" => to_json(
            b.recover_confirm(&text(args, "email"), &text(args, "code"))
                .await?,
        ),
        "addAccess" => to_json(b.add_access(account(), consent).await?),
        "removeAccess" => to_json(b.remove_access(account()).await?),
        "remoteCalendars" => to_json(b.remote_calendars(account()).await?),
        "bookings" => {
            let query = BookingQuery {
                view: View::parse(&text(args, "view")).unwrap_or_default(),
                q: text(args, "q"),
                event_type: text(args, "eventType"),
                cursor: args["cursor"].as_str().map(Into::into),
            };
            let (page, offline) = b.bookings(query).await?;
            Ok(json!({ "bookings": page.bookings, "cursor": page.cursor, "offline": offline }))
        }
        "booking" => to_json(b.booking(&text(args, "id")).await?),
        "act" => to_json(
            b.act(
                &text(args, "id"),
                &text(args, "action"),
                &text(args, "value"),
            )
            .await?,
        ),
        "singleUse" => Ok(json!({ "url": b.single_use(&text(args, "eventType")).await? })),
        "slots" => {
            let query = SlotQuery {
                from: text(args, "from"),
                to: text(args, "to"),
                timezone: text(args, "timezone"),
                duration: args["duration"].as_u64().map(|d| d as u32),
            };
            to_json(b.slots(&text(args, "eventType"), query).await?)
        }
        "oneOff" => Ok(json!({ "url": b.one_off(parse::<OneOff>(args)?).await? })),
        "exportCsv" => {
            let view = View::parse(&text(args, "view")).unwrap_or_default();
            let path = url::Url::parse(&text(args, "file"))
                .ok()
                .and_then(|u| u.to_file_path().ok())
                .ok_or_else(|| Refusal::text("Choose where to save the file."))?;
            Ok(json!({ "path": b.export_csv(view, path).await? }))
        }
        "webhooks" => to_json(b.webhooks().await?),
        "saveWebhook" => to_json(b.put_webhook(parse::<Webhook>(args)?).await?),
        "deleteWebhook" => to_json(b.delete_webhook(&text(args, "id")).await?),
        "insights" => to_json(b.insights(&text(args, "from"), &text(args, "to")).await?),
        _ => Err(Refusal::text("Unknown booking call.")),
    }
}
