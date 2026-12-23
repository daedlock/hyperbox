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
    resolver.favicon = None;
    resolver.dicebear = None;
    resolver
}

/// No Logo.dev token, so the chain asks Gravatar, the favicon service and DiceBear.
fn fake_chain_remote(dir: &Path, server: &MockServer) -> Resolver {
    let mut resolver = Resolver::new(dir, Arc::new(()), None).unwrap();
    resolver.gravatar = Provider::new(&format!("{}/avatar", server.uri()));
    resolver.favicon = Some(Provider::new(&format!("{}/favicon", server.uri())));
    resolver.dicebear = Some(Provider::new(&format!("{}/dicebear", server.uri())));
    resolver
}

const LOGOS: Policy = Policy {
    logos: true,
    gravatar: false,
    faces: None,
    offline: false,
};

const BOTH: Policy = Policy {
    logos: true,
    gravatar: true,
    faces: None,
    offline: false,
};

fn with_faces(style: FaceStyle) -> Policy {
    Policy {
        faces: Some(style),
        ..BOTH
    }
}

fn favicon_hit() -> ResponseTemplate {
    ResponseTemplate::new(200)
        .insert_header("content-location", "https://example.com/favicon.ico")
        .set_body_bytes(png(32, 32))
}

async fn requested(server: &MockServer) -> Vec<String> {
    let requests = server.received_requests().await.unwrap();
    requests.iter().map(|r| r.url.path().to_owned()).collect()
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
        faces: None,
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
        faces: None,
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
fn account_photos_crop_to_a_square_and_reject_unsafe_images() {
    let thumb = account_thumbnail(&png(300, 100)).unwrap();
    let size = image::load_from_memory(&thumb).unwrap();
    assert_eq!((size.width(), size.height()), (THUMB_SIZE, THUMB_SIZE));
    assert!(account_thumbnail(&png(8192, 1)).is_some());
    for bytes in [
        png(8193, 1),
        png(1, 8193),
        vec![0; MAX_ACCOUNT_IMAGE_BYTES + 1],
        Vec::new(),
        png(1, 1)[..24].to_vec(),
        b"GIF89a\x01\x00\x01\x00\x00\x00\x00;".to_vec(),
    ] {
        assert!(account_thumbnail(&bytes).is_none());
    }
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

#[tokio::test]
async fn favicons_come_from_the_registrable_domain() {
    let dir = tempdir().unwrap();
    let server = MockServer::start().await;
    let resolver = fake_chain_remote(dir.path(), &server);
    for site in ["example.com", "shop.co.uk", "evil.github.io"] {
        Mock::given(path("/favicon"))
            .and(query_param("url", format!("https://{site}")))
            .respond_with(favicon_hit())
            .expect(1)
            .mount(&server)
            .await;
    }

    for sender in [
        "news@mail.news.example.com",
        "alerts@alerts.shop.co.uk",
        "x@evil.github.io",
    ] {
        let photo = resolver.resolve("work", sender, LOGOS).await.unwrap();
        assert!(photo.is_some(), "{sender}");
    }
    // A public suffix is no one's site.
    for sender in ["x@github.io", "x@co.uk"] {
        assert!(
            resolver
                .resolve("work", sender, LOGOS)
                .await
                .unwrap()
                .is_none()
        );
    }
    assert_eq!(requested(&server).await.len(), 3);
}

#[tokio::test]
async fn googles_default_favicon_is_a_miss() {
    let dir = tempdir().unwrap();
    let server = MockServer::start().await;
    let resolver = fake_chain_remote(dir.path(), &server);
    // Google's globe names no source, whatever its status.
    Mock::given(path("/favicon"))
        .and(query_param("url", "https://globe-site.org"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(png(16, 16)))
        .mount(&server)
        .await;
    Mock::given(path("/favicon"))
        .and(query_param("url", "https://missing-site.org"))
        .respond_with(ResponseTemplate::new(404).set_body_bytes(png(16, 16)))
        .mount(&server)
        .await;
    Mock::given(path("/favicon"))
        .and(query_param("url", "https://found-site.org"))
        .respond_with(favicon_hit())
        .mount(&server)
        .await;

    let resolve = |sender| resolver.resolve("work", sender, LOGOS);
    assert!(resolve("a@globe-site.org").await.unwrap().is_none());
    assert!(resolve("a@missing-site.org").await.unwrap().is_none());
    assert!(resolve("a@found-site.org").await.unwrap().is_some());
}

#[tokio::test]
async fn a_network_failure_is_not_cached_as_a_miss() {
    let dir = tempdir().unwrap();
    let mut resolver = Resolver::new(dir.path(), Arc::new(()), None).unwrap();
    // Nothing listens on port 9 (discard) here: the connection fails.
    resolver.favicon = Some(Provider::new("http://127.0.0.1:9/favicon"));
    resolver.dicebear = None;

    let photo = resolver
        .resolve("work", "a@example.com", LOGOS)
        .await
        .unwrap();
    assert!(photo.is_none());
    let key = Source::Favicon("example.com").cache_key();
    assert!(resolver.cache.get(key).await.unwrap().is_none());
}

#[tokio::test]
async fn dicebear_gets_a_salted_hash_and_only_the_sources_hear_of_a_sender() {
    let dir = tempdir().unwrap();
    let server = MockServer::start().await;
    let resolver = fake_chain_remote(dir.path(), &server);
    let email = "person@gmail.com";
    let gravatar = hex::encode(Sha256::digest(email));
    Mock::given(path(format!("/avatar/{gravatar}")))
        .respond_with(ResponseTemplate::new(404))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(path("/dicebear/notionists-neutral/png"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(png(64, 64)))
        .expect(1)
        .mount(&server)
        .await;

    assert!(
        resolver
            .resolve("work", email, with_faces(FaceStyle::Notionists))
            .await
            .unwrap()
            .is_some()
    );

    // A shared mail domain gets no favicon request, and no request names the address.
    assert_eq!(
        requested(&server).await,
        [
            format!("/avatar/{gravatar}"),
            "/dicebear/notionists-neutral/png".to_owned()
        ]
    );
    let requests = server.received_requests().await.unwrap();
    let seed = requests[1]
        .url
        .query_pairs()
        .find(|(k, _)| k == "seed")
        .unwrap()
        .1
        .into_owned();
    assert_ne!(seed, gravatar);
    assert!(requests.iter().all(|r| !r.url.as_str().contains("person")));

    // The salt stays with this install's cache, and another install has its own.
    let again = Resolver::new(dir.path(), Arc::new(()), None).unwrap();
    assert_eq!(again.salt, resolver.salt);
    let other = tempdir().unwrap();
    let other = Resolver::new(other.path(), Arc::new(()), None).unwrap();
    assert_ne!(other.salt, resolver.salt);
}

#[tokio::test]
async fn faces_do_not_need_gravatar_and_each_style_has_its_own_picture() {
    let dir = tempdir().unwrap();
    let server = MockServer::start().await;
    let resolver = fake_chain_remote(dir.path(), &server);
    // Each style answers a picture of its own height, so a mixed-up cache shows.
    for (height, style) in (1..).zip(FaceStyle::ALL) {
        Mock::given(path(format!("/dicebear/{}/png", style.as_str())))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(png(96, height)))
            .expect(1)
            .mount(&server)
            .await;
    }
    let resolve = |faces, offline| {
        let policy = Policy {
            faces,
            offline,
            ..Policy::default()
        };
        resolver.resolve("work", "person@example.com", policy)
    };

    for offline in [false, true] {
        for (height, style) in (1..).zip(FaceStyle::ALL) {
            let face = resolve(Some(style), offline).await.unwrap().unwrap();
            let face = image::load_from_memory_with_format(&face, ImageFormat::Png).unwrap();
            assert_eq!(face.height(), height, "{style:?}, offline {offline}");
        }
    }
    assert!(resolve(None, false).await.unwrap().is_none());

    // Only a line drawing asks for a ground, and Gravatar hears of nobody.
    for request in server.received_requests().await.unwrap() {
        let drawing = ["notionists", "lorelei", "open-peeps"]
            .iter()
            .any(|style| request.url.path().contains(style));
        let ground = request
            .url
            .query_pairs()
            .any(|(k, _)| k == "backgroundColor");
        assert_eq!(ground, drawing, "{}", request.url);
        assert!(request.url.path().starts_with("/dicebear/"));
    }
}

#[test]
fn a_face_style_is_one_of_the_list() {
    for style in FaceStyle::ALL {
        assert_eq!(FaceStyle::parse(style.as_str()), Some(style));
    }
    for other in ["", "initials", "adventurer", "../thumbs", "Thumbs"] {
        assert_eq!(FaceStyle::parse(other), None, "{other}");
    }
}
