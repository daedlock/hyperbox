use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use hyperbox_caldav::{CalDav, Calendar, Credentials, SyncSupport};
use hyperbox_conformance::caldav::{FakeCalDav, PASSWORD};
use hyperbox_core::contract::source::TokenSource;
use hyperbox_core::contract::{BoxFuture, Error, Result};
use tokio::sync::Barrier;

use crate::{client, discover};

const FASTMAIL: &str = "lina@fastmail.com";

fn by_name<'a>(calendars: &'a [Calendar], name: &str) -> &'a Calendar {
    calendars
        .iter()
        .find(|c| c.name == name)
        .unwrap_or_else(|| panic!("no {name} in {calendars:?}"))
}

#[tokio::test]
async fn the_list_has_name_color_writable_and_sync_support() {
    let fake = Arc::new(FakeCalDav::fastmail(FASTMAIL).await);
    let service = discover(&fake, FASTMAIL).await;

    let calendars = client(&fake, FASTMAIL, &service).calendars().await.unwrap();

    let mut names: Vec<_> = calendars.iter().map(|c| c.name.as_str()).collect();
    names.sort();
    // The task list, the inbox and the home itself are left out.
    assert_eq!(names, ["Holidays", "Personal & family", "Shared"]);
    let personal = by_name(&calendars, "Personal & family");
    assert_eq!(
        personal.href,
        "/dav/calendars/user/lina@fastmail.com/personal/"
    );
    assert_eq!(personal.color.as_deref(), Some("#3a87ad"));
    assert!(personal.writable);
    assert_eq!(
        personal.sync,
        SyncSupport {
            collection: true,
            ctag: true
        }
    );
    let holidays = by_name(&calendars, "Holidays");
    assert!(!holidays.writable);
    assert_eq!(holidays.color.as_deref(), Some("#e6c800"));
    assert_eq!(
        holidays.sync,
        SyncSupport {
            collection: false,
            ctag: true
        }
    );
    // No component set: the collection takes events too. `all` covers write.
    assert!(by_name(&calendars, "Shared").writable);
}

#[tokio::test]
async fn icloud_calendars_come_from_the_partition_host() {
    let fake = Arc::new(FakeCalDav::icloud("lina@icloud.com").await);
    let service = discover(&fake, "lina@icloud.com").await;

    let calendars = client(&fake, "lina@icloud.com", &service)
        .calendars()
        .await
        .unwrap();

    assert_eq!(calendars.len(), 3);
    assert_eq!(
        fake.requests("p34-caldav.icloud.com").await,
        ["PROPFIND /123456/calendars/"]
    );
}

#[tokio::test]
async fn a_calendar_without_a_name_or_privileges_gets_its_path_name_and_is_writable() {
    let fake = Arc::new(FakeCalDav::self_hosted("lina@example.com").await);
    let service = discover(&fake, "lina@example.com").await;

    let calendars = client(&fake, "lina@example.com", &service)
        .calendars()
        .await
        .unwrap();

    assert_eq!(calendars.len(), 1);
    assert_eq!(calendars[0].name, "personal");
    assert_eq!(calendars[0].color, None);
    assert!(calendars[0].writable);
    assert_eq!(
        calendars[0].sync,
        SyncSupport {
            collection: true,
            ctag: false
        }
    );
}

#[tokio::test]
async fn a_calendar_href_on_another_host_is_left_out() {
    let fake = FakeCalDav::fastmail(FASTMAIL).await;
    fake.state("caldav.fastmail.com")
        .collections
        .insert("https://evil.example.net/x/".into(), Default::default());
    let fake = Arc::new(fake);
    let service = discover(&fake, FASTMAIL).await;

    let calendars = client(&fake, FASTMAIL, &service).calendars().await.unwrap();

    assert!(calendars.iter().all(|c| !c.href.contains("evil")));
    assert_eq!(calendars.len(), 3);
}

#[tokio::test]
async fn a_401_is_auth() {
    let fake = Arc::new(FakeCalDav::fastmail(FASTMAIL).await);
    let service = discover(&fake, FASTMAIL).await;

    let err = CalDav::new(
        fake.clone(),
        Credentials::new(FASTMAIL, "revoked"),
        service.home,
        service.quirks,
    )
    .unwrap()
    .calendars()
    .await
    .unwrap_err();

    assert!(matches!(err, Error::Auth(_)), "{err:?}");
}

#[tokio::test]
async fn busy_and_failed_servers_are_server_errors_with_their_wait() {
    let fake = Arc::new(FakeCalDav::fastmail(FASTMAIL).await);
    let service = discover(&fake, FASTMAIL).await;
    for (status, retry_after, expected) in [
        (503, Some("120"), Some(120)),
        (500, Some("7"), Some(7)),
        (502, None, None),
        (429, None, Some(30)),
    ] {
        fake.state("caldav.fastmail.com")
            .faults
            .push_back((status, retry_after));

        // A new client each time: a busy answer holds every lane of its limiter.
        let err = client(&fake, FASTMAIL, &service)
            .calendars()
            .await
            .unwrap_err();

        match err {
            Error::Server {
                retry_after: got, ..
            } => assert_eq!(got, expected, "{status}"),
            err => panic!("{status}: {err:?}"),
        }
    }
}

#[tokio::test]
async fn other_client_errors_are_rejected_and_never_retried() {
    let fake = Arc::new(FakeCalDav::fastmail(FASTMAIL).await);
    let service = discover(&fake, FASTMAIL).await;
    fake.state("caldav.fastmail.com")
        .faults
        .push_back((403, None));

    let err = client(&fake, FASTMAIL, &service)
        .calendars()
        .await
        .unwrap_err();

    assert!(matches!(err, Error::Rejected(_)), "{err:?}");
    assert!(!err.is_transient());
}

#[tokio::test]
async fn an_unreachable_host_is_offline_and_its_text_names_no_url_or_secret() {
    let fake = Arc::new(FakeCalDav::new());
    let home = "https://caldav.gone.example.com/dav/calendars/user/lina@example.com/"
        .parse()
        .unwrap();

    let credentials = Credentials::new("lina@example.com", PASSWORD);
    let err = CalDav::new(fake, credentials, home, Default::default())
        .unwrap()
        .calendars()
        .await
        .unwrap_err();

    assert!(matches!(err, Error::Offline(_)), "{err:?}");
    let text = err.to_string();
    for secret in ["gone.example.com", "lina", PASSWORD, "127.0.0.1"] {
        assert!(!text.contains(secret), "{text}");
    }
}

#[tokio::test]
async fn a_plain_http_home_is_refused() {
    let fake = Arc::new(FakeCalDav::fastmail(FASTMAIL).await);
    let home = "http://caldav.fastmail.com/dav/calendars/user/lina@fastmail.com/"
        .parse()
        .unwrap();

    let result = CalDav::new(
        fake.clone(),
        Credentials::new(FASTMAIL, PASSWORD),
        home,
        Default::default(),
    );

    assert!(matches!(result, Err(Error::Rejected(_))));
    assert!(fake.requests("caldav.fastmail.com").await.is_empty());
}

#[tokio::test]
async fn an_answer_over_the_size_limit_is_a_server_error() {
    let fake = Arc::new(FakeCalDav::fastmail(FASTMAIL).await);
    let service = discover(&fake, FASTMAIL).await;
    fake.edit("caldav.fastmail.com", "personal/", |c| {
        c.name = Some("x".repeat(2 << 20));
    });

    let err = client(&fake, FASTMAIL, &service)
        .calendars()
        .await
        .unwrap_err();

    assert!(matches!(err, Error::Server { .. }), "{err:?}");
}

#[tokio::test]
async fn a_trailing_slash_redirect_on_the_home_is_followed() {
    let fake = Arc::new(FakeCalDav::fastmail(FASTMAIL).await);
    let mut service = discover(&fake, FASTMAIL).await;
    fake.state("caldav.fastmail.com").slash_redirects = true;
    service
        .home
        .set_path("/dav/calendars/user/lina@fastmail.com");
    fake.forget_requests("caldav.fastmail.com").await;

    let calendars = client(&fake, FASTMAIL, &service).calendars().await.unwrap();

    assert_eq!(calendars.len(), 3);
    assert_eq!(
        fake.requests("caldav.fastmail.com").await,
        [
            "PROPFIND /dav/calendars/user/lina@fastmail.com",
            "PROPFIND /dav/calendars/user/lina@fastmail.com/"
        ]
    );
}

#[tokio::test]
async fn concurrent_bearer_requests_repair_one_refused_token() {
    struct Rotating {
        first_reads: Barrier,
        invalidations: AtomicUsize,
    }
    impl TokenSource for Rotating {
        fn access_token(&self) -> BoxFuture<'_, Result<String>> {
            Box::pin(async {
                if self.invalidations.load(Ordering::SeqCst) == 0 {
                    self.first_reads.wait().await;
                    return Ok("expired".into());
                }
                Ok("fresh".into())
            })
        }
        fn invalidate(&self, token: &str) {
            assert_eq!(token, "expired");
            self.invalidations.fetch_add(1, Ordering::SeqCst);
        }
    }

    let fake = Arc::new(FakeCalDav::fastmail(FASTMAIL).await);
    let service = discover(&fake, FASTMAIL).await;
    fake.state("caldav.fastmail.com").bearer = Some("fresh".into());
    let tokens = Arc::new(Rotating {
        first_reads: Barrier::new(2),
        invalidations: AtomicUsize::new(0),
    });
    let caldav = CalDav::new(
        fake.clone(),
        Credentials::bearer(FASTMAIL, tokens.clone()),
        service.home,
        service.quirks,
    )
    .unwrap();

    let (a, b) = tokio::join!(caldav.calendars(), caldav.calendars());
    assert_eq!(a.unwrap().len(), 3);
    assert_eq!(b.unwrap().len(), 3);
    assert_eq!(tokens.invalidations.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_429_slows_down_the_caldav_limiter() {
    use std::time::{Duration, Instant};

    let fake = Arc::new(FakeCalDav::fastmail(FASTMAIL).await);
    let service = discover(&fake, FASTMAIL).await;
    fake.state("caldav.fastmail.com")
        .faults
        .push_back((429, Some("0")));
    let caldav = client(&fake, FASTMAIL, &service);

    let err = caldav.calendars().await.unwrap_err();
    assert!(
        matches!(
            err,
            Error::Server {
                retry_after: Some(0),
                ..
            }
        ),
        "{err:?}"
    );

    // `slow_down()` empties the burst and halves the rate (10/s -> 5/s, ~200 ms per request).
    let start = Instant::now();
    caldav.calendars().await.unwrap();
    assert!(
        start.elapsed() >= Duration::from_millis(180),
        "expected slowed rate (>= 180 ms), got {:?}",
        start.elapsed()
    );
}
