use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};
use tempfile::tempdir;
use wiremock::{
    Mock, MockServer, ResponseTemplate,
    matchers::{method, path, query_param},
};

fn png(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = Cursor::new(Vec::new());
    image::RgbaImage::new(width, height)
        .write_to(&mut bytes, ImageFormat::Png)
        .unwrap();
    bytes.into_inner()
}

fn fake_remote(dir: &Path, server: &MockServer, contacts: Arc<dyn ContactPhotos>) -> Resolver {
    let mut resolver = Resolver::new(dir, contacts, Some("fixture".to_owned())).unwrap();
    resolver.logo = Provider::new(&server.uri());
    resolver.gravatar = Provider::new(&format!("{}/avatar", server.uri()));
    resolver
}

struct AddressBook(AtomicUsize);
impl ContactPhotos for AddressBook {
    fn photo(&self, account: &str, email: &str) -> io::Result<Option<Vec<u8>>> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Ok((account == "work" && email == "Person@example.com").then(|| png(256, 128)))
    }
}

#[tokio::test]
async fn sender_fixture_contacts_policy_and_offline_cache() {
    let dir = tempdir().unwrap();
    let book = Arc::new(AddressBook(AtomicUsize::new(0)));
    let server = MockServer::start().await;
    let resolver = fake_remote(dir.path(), &server, book.clone());
    let policy = Policy {
        logos: true,
        gravatar: true,
        offline: false,
    };

    let photo = resolver
        .resolve("work", "Person@example.com", policy)
        .await
        .unwrap()
        .unwrap();
    let thumb = image::load_from_memory_with_format(&photo, ImageFormat::Png).unwrap();
    assert_eq!((thumb.width(), thumb.height()), (96, 48));
    assert!(
        resolver
            .resolve("personal", "Person@example.com", Policy::default())
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        resolver
            .resolve("work", "person@example.com", Policy::default())
            .await
            .unwrap()
            .is_none()
    );

    let domains_only = Policy {
        gravatar: false,
        ..policy
    };
    assert!(
        resolver
            .resolve("work", "person@gmail.com", domains_only)
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        resolver
            .resolve("work", "other@example.com", Policy::default())
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(server.received_requests().await.unwrap().len(), 0);

    Mock::given(method("GET"))
        .and(path("/example.com"))
        .and(query_param("token", "fixture"))
        .and(query_param("fallback", "404"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(png(300, 300)))
        .expect(1)
        .mount(&server)
        .await;
    let (a, b) = tokio::join!(
        resolver.resolve("work", "one@example.com", policy),
        resolver.resolve("work", "two@EXAMPLE.COM", policy),
    );
    let logo = a.unwrap().unwrap();
    assert_eq!(b.unwrap().unwrap(), logo);

    Mock::given(method("GET"))
        .and(path("/example.org"))
        .respond_with(ResponseTemplate::new(404))
        .expect(1)
        .mount(&server)
        .await;
    assert!(
        resolver
            .resolve("work", "none@example.org", domains_only)
            .await
            .unwrap()
            .is_none()
    );
    let count = book.0.load(Ordering::SeqCst);
    drop(resolver);

    let reopened = fake_remote(dir.path(), &server, book.clone());
    let offline = Policy {
        offline: true,
        ..policy
    };
    assert_eq!(
        reopened
            .resolve("work", "Person@example.com", offline)
            .await
            .unwrap()
            .unwrap(),
        photo
    );
    assert_eq!(
        reopened
            .resolve("work", "one@example.com", offline)
            .await
            .unwrap()
            .unwrap(),
        logo
    );
    assert!(
        reopened
            .resolve("work", "one@example.com", Policy::default())
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        reopened
            .resolve("work", "none@example.org", domains_only)
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(
        book.0.load(Ordering::SeqCst),
        count,
        "contact hits and misses survive restart"
    );
    assert!(
        reopened
            .resolve("work", "uncached@example.net", offline)
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(server.received_requests().await.unwrap().len(), 2);
}

#[tokio::test]
async fn sender_fixture_gravatar_fallback_sends_only_the_hash() {
    let dir = tempdir().unwrap();
    let server = MockServer::start().await;
    let resolver = fake_remote(dir.path(), &server, Arc::new(()));
    // Published SHA-256 example in the Gravatar hashing documentation.
    let digest = "84059b07d4be67b806386c0aad8070a23f18836bbaae342275dc0a83414c32ee";
    Mock::given(path("/example.com"))
        .respond_with(ResponseTemplate::new(404))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(path(format!("/avatar/{digest}")))
        .and(query_param("d", "404"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(png(1, 1)))
        .expect(1)
        .mount(&server)
        .await;
    let policy = Policy {
        logos: true,
        gravatar: true,
        offline: false,
    };
    assert!(
        resolver
            .resolve("work", " MyEmailAddress@example.com ", policy)
            .await
            .unwrap()
            .is_some()
    );
    let requests = server.received_requests().await.unwrap();
    assert_eq!(requests[0].url.path(), "/example.com");
    assert!(
        requests
            .iter()
            .all(|r| !r.url.as_str().to_lowercase().contains("myemailaddress"))
    );
    assert!(!requests[1].url.as_str().contains("token"));
}

#[tokio::test]
async fn sender_fixture_unauthorized_stops_requests_without_storing_misses() {
    let dir = tempdir().unwrap();
    let server = MockServer::start().await;
    let policy = Policy {
        logos: true,
        ..Default::default()
    };
    Mock::given(path("/example.com"))
        .respond_with(ResponseTemplate::new(401))
        .expect(1)
        .mount(&server)
        .await;
    let resolver = fake_remote(dir.path(), &server, Arc::new(()));
    for email in ["a@example.com", "b@example.org"] {
        assert!(
            resolver
                .resolve("work", email, policy)
                .await
                .unwrap()
                .is_none()
        );
    }
    assert_eq!(server.received_requests().await.unwrap().len(), 1);
    let second_server = MockServer::start().await;
    Mock::given(path("/example.com"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(png(1, 1)))
        .expect(1)
        .mount(&second_server)
        .await;
    let retried = fake_remote(dir.path(), &second_server, Arc::new(()));
    assert!(
        retried
            .resolve("work", "a@example.com", policy)
            .await
            .unwrap()
            .is_some()
    );
}

#[test]
fn sender_fixture_rejects_unsafe_images_and_domains() {
    for bytes in [
        b"<svg onload='fetch()'/>".to_vec(),
        vec![0; MAX_BYTES + 1],
        png(2049, 1),
    ] {
        assert!(thumbnail(&bytes).is_none());
    }
    for domain in [
        "gmail.com",
        "foo.gmail.com",
        "privaterelay.appleid.local",
        "127.0.0.1",
        "localhost",
        "a..b",
        "x/y.com",
        "foo@other.com",
        "x.org?token=1",
        "not-public.lan",
        "pm.me",
    ] {
        assert!(!company_domain(domain), "{domain}");
    }
    assert!(company_domain("notgmail.com"));
}

#[tokio::test]
async fn sender_fixture_cache_evicts_oldest_entries() {
    let dir = tempdir().unwrap();
    let cache = Cache::open(dir.path()).unwrap();
    // Fill the cache once to exercise the production write transaction at its cap.
    let db = rusqlite::Connection::open(dir.path().join("avatars.sqlite3")).unwrap();
    db.execute(
        "WITH RECURSIVE list(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM list WHERE n < ?1)
        INSERT INTO avatar(source_key, expires) SELECT n, 0 FROM list",
        [cache::ENTRY_LIMIT],
    )
    .unwrap();
    cache.put([1; 32], Some(png(1, 1)), 3600).await.unwrap();
    assert_eq!(
        db.query_one("SELECT count(*) FROM avatar", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        cache::ENTRY_LIMIT
    );
    assert_eq!(
        db.query_one("SELECT min(rowid) FROM avatar", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        2
    );
}

#[tokio::test]
async fn sender_fixture_cancelled_contact_keeps_worker_until_native_call_returns() {
    use std::sync::Barrier;
    struct BusyBook {
        calls: AtomicUsize,
        started: tokio::sync::Notify,
        finish: Barrier,
    }
    impl ContactPhotos for BusyBook {
        fn photo(&self, _: &str, _: &str) -> io::Result<Option<Vec<u8>>> {
            if self.calls.fetch_add(1, Ordering::Relaxed) == 0 {
                self.started.notify_one();
                self.finish.wait();
            }
            Err(io::Error::other("address book unavailable"))
        }
    }
    let dir = tempdir().unwrap();
    let book = Arc::new(BusyBook {
        calls: AtomicUsize::new(0),
        started: tokio::sync::Notify::new(),
        finish: Barrier::new(2),
    });
    let resolver = Arc::new(Resolver::new(dir.path(), book.clone(), None).unwrap());
    let worker = tokio::spawn({
        let resolver = resolver.clone();
        async move {
            resolver
                .resolve("work", "one@example.com", Policy::default())
                .await
        }
    });
    book.started.notified().await;
    worker.abort();
    assert!(worker.await.unwrap_err().is_cancelled());
    let available = resolver.workers.available_permits();
    book.finish.wait();
    assert_eq!(available, 3, "native work outlives the row future");
    let all_workers = resolver.workers.acquire_many(4).await.unwrap();
    assert!(resolver.contacts_retry_at.load(Ordering::Relaxed) > now());
    drop(all_workers);
    // A second address immediately falls back while the address book is unavailable.
    assert!(
        resolver
            .resolve("work", "two@example.com", Policy::default())
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(book.calls.load(Ordering::Relaxed), 1);
}
