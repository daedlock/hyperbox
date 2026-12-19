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
    resolver.bimi = Provider::new("");
    resolver.gravatar = Provider::new(&format!("{}/avatar", server.uri()));
    resolver.apple_touch_icon = Provider::new("");
    resolver.favicon = Provider::new("");
    resolver.dicebear = Provider::new("");
    resolver
}

fn fake_chain_remote(dir: &Path, server: &MockServer) -> Resolver {
    let mut resolver = Resolver::new(dir, Arc::new(()), None).unwrap();
    resolver.logo = Provider::new("");
    resolver.bimi = Provider::new(&format!("{}/bimi", server.uri()));
    resolver.gravatar = Provider::new(&format!("{}/avatar", server.uri()));
    resolver.apple_touch_icon = Provider::new(&format!("{}/apple", server.uri()));
    resolver.favicon = Provider::new(&format!("{}/favicon", server.uri()));
    resolver.dicebear = Provider::new(&format!("{}/dicebear", server.uri()));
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

#[test]
fn apex_domain_handles_subdomains_and_two_part_tlds() {
    assert_eq!(apex_domain("example.com"), "example.com");
    assert_eq!(apex_domain("mail.news.example.com"), "example.com");
    assert_eq!(apex_domain("alerts.shop.co.uk"), "shop.co.uk");
    assert_eq!(apex_domain("shop.co.uk"), "shop.co.uk");
}

#[tokio::test]
async fn bimi_svg_logo_resolves_and_rasterizes_to_png() {
    let dir = tempdir().unwrap();
    let server = MockServer::start().await;
    let resolver = fake_chain_remote(dir.path(), &server);
    let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32"><rect width="32" height="32" fill="blue"/></svg>"#;
    let logo_url = format!("{}/logo.svg", server.uri());
    let doh = serde_json::json!({
        "Answer": [{ "data": format!("\"v=BIMI1; l={logo_url}; a=\"") }]
    });
    Mock::given(method("GET"))
        .and(path("/bimi"))
        .and(query_param("name", "default._bimi.acme.com"))
        .and(query_param("type", "TXT"))
        .respond_with(ResponseTemplate::new(200).set_body_json(doh))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/logo.svg"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(svg.as_slice()))
        .expect(1)
        .mount(&server)
        .await;

    let policy = Policy {
        logos: true,
        gravatar: false,
        offline: false,
    };
    let resolved = resolver
        .resolve("work", "hello@mail.acme.com", policy)
        .await
        .unwrap()
        .expect("BIMI SVG should rasterize");
    let thumb = image::load_from_memory_with_format(&resolved, ImageFormat::Png).unwrap();
    assert_eq!((thumb.width(), thumb.height()), (96, 96));
}

#[tokio::test]
async fn multi_source_chain_falls_back_through_apple_favicon_and_dicebear() {
    let dir = tempdir().unwrap();
    let server = MockServer::start().await;
    let resolver = fake_chain_remote(dir.path(), &server);

    // 1. Apple touch icon hit when BIMI and Gravatar miss.
    Mock::given(path("/bimi"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({})))
        .mount(&server)
        .await;
    Mock::given(path("/apple/alpha.com/apple-touch-icon.png"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(png(40, 40)))
        .expect(1)
        .mount(&server)
        .await;
    let logos_only = Policy {
        logos: true,
        gravatar: false,
        offline: false,
    };
    assert!(
        resolver
            .resolve("work", "hi@alpha.com", logos_only)
            .await
            .unwrap()
            .is_some()
    );

    // 2. Favicon hit when Apple touch icon misses.
    Mock::given(path("/apple/beta.com/apple-touch-icon.png"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&server)
        .await;
    Mock::given(path("/favicon"))
        .and(query_param("url", "https://beta.com"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(png(32, 32)))
        .expect(1)
        .mount(&server)
        .await;
    assert!(
        resolver
            .resolve("work", "hi@beta.com", logos_only)
            .await
            .unwrap()
            .is_some()
    );

    // 3. DiceBear hit when Gravatar misses on a shared mail domain, sending only the hash.
    let email = "person@gmail.com";
    let digest = hex::encode(Sha256::digest(email));
    Mock::given(path(format!("/avatar/{digest}")))
        .respond_with(ResponseTemplate::new(404))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(path("/dicebear"))
        .and(query_param("seed", digest.as_str()))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(png(64, 64)))
        .expect(1)
        .mount(&server)
        .await;
    let both = Policy {
        logos: true,
        gravatar: true,
        offline: false,
    };
    assert!(
        resolver
            .resolve("work", email, both)
            .await
            .unwrap()
            .is_some()
    );
    let requests = server.received_requests().await.unwrap();
    assert!(
        requests
            .iter()
            .all(|r| !r.url.as_str().to_lowercase().contains("person@gmail"))
    );
}
