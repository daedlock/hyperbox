use super::images::{Budget, MAX_FETCHES, MAX_FILE_BYTES, MAX_IMAGES, fetch, web_image};
use super::*;
use hyperbox_core::contract::model::{AccountId, Address, MessageId};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use wiremock::matchers::any;
use wiremock::{Mock, MockServer, ResponseTemplate};

fn sample_meta(subject: &str) -> MessageMeta {
    MessageMeta {
        id: MessageId(7),
        account: AccountId(1),
        remote_id: "1".into(),
        message_id: None,
        in_reply_to: None,
        references: Vec::new(),
        provider_thread: None,
        subject: subject.into(),
        from: Address {
            name: Some("Alex Example".into()),
            email: "alex@shop.example.com".into(),
        },
        reply_to: Vec::new(),
        to: vec![Address {
            name: None,
            email: "sam@example.com".into(),
        }],
        cc: Vec::new(),
        bcc: Vec::new(),
        date: 1_700_000_000,
        snippet: String::new(),
        size: 0,
        flags: Default::default(),
        folders: Vec::new(),
        automated: false,
        list_post: None,
        attachments: Vec::new(),
    }
}

fn request(block_remote: bool, allowed: &[&str], once: &[i64]) -> Request {
    Request {
        thread: 1,
        message: -1,
        file: "file:///tmp/x.pdf".into(),
        look: String::new(),
        font: "Sans".into(),
        size: 14,
        block_remote,
        allowed: allowed.iter().map(|s| s.to_string()).collect(),
        once: once.to_vec(),
    }
}

/// A server that answers every request with an image and counts nothing itself: the test reads
/// what it received.
async fn image_server() -> MockServer {
    let server = MockServer::start().await;
    Mock::given(any())
        .respond_with(ResponseTemplate::new(200).set_body_bytes(vec![0x89, b'P', b'N', b'G']))
        .mount(&server)
        .await;
    server
}

fn no_part(_: String) -> std::future::Ready<Option<Vec<u8>>> {
    std::future::ready(None)
}

fn room() -> Budget {
    Budget::new(MAX_FILE_BYTES)
}

#[test]
fn pdf_filename_sanitizes_and_bounds_subject() {
    assert_eq!(pdf_filename("Invoice #42: Q1/Q2"), "Invoice #42- Q1-Q2.pdf");
    assert_eq!(pdf_filename("   ...  "), "message.pdf");
    assert_eq!(pdf_filename(""), "message.pdf");
    let long = "a".repeat(120);
    assert_eq!(pdf_filename(&long).len(), FILENAME_MAX_LEN + 4);
}

#[test]
fn header_escapes_and_names_the_subject_once() {
    let meta = sample_meta("Hello <script>alert(1)</script>");
    let first = header(&meta, true);
    assert!(first.contains("Hello &lt;script&gt;alert(1)&lt;/script&gt;"));
    assert!(first.contains("Alex Example &lt;alex@shop.example.com&gt;"));
    assert!(!first.contains("<b>Cc:</b>"));
    assert!(!header(&meta, false).contains("<h1>"));
}

#[test]
fn long_quotes_open() {
    let page = "<details class=\"hb-quote\" id=\"hb-quote-0\"><summary>s</summary>q</details>";
    assert!(open_quotes(page).contains("<details class=\"hb-quote\" open id=\"hb-quote-0\">"));
}

#[test]
fn remote_images_follow_the_reader_rule() {
    let meta = sample_meta("Receipt");
    assert!(request(false, &[], &[]).remote_images(&meta));
    assert!(!request(true, &[], &[]).remote_images(&meta));
    assert!(request(true, &["shop.example.com"], &[]).remote_images(&meta));
    assert!(!request(true, &["other.example.com"], &[]).remote_images(&meta));
    assert!(request(true, &[], &[7]).remote_images(&meta));
}

type Asked = Arc<std::sync::Mutex<Vec<String>>>;

/// A web fetch that records the URLs it is asked for.
fn counting_web() -> (
    Asked,
    impl Fn(String) -> std::future::Ready<Option<Vec<u8>>> + Clone + Send + 'static,
) {
    let asked = Arc::new(std::sync::Mutex::new(Vec::new()));
    let log = Arc::clone(&asked);
    let web = move |url: String| {
        log.lock().unwrap().push(url);
        std::future::ready(Some(vec![9]))
    };
    (asked, web)
}

#[tokio::test]
async fn a_blocked_sender_gets_no_request() {
    let (asked, web) = counting_web();
    let keys = vec!["https://track.example.com/pixel.png".to_owned()];
    let images = fetch(keys, false, no_part, web, &mut room()).await;
    assert!(images.iter().all(|(_, bytes)| bytes.is_empty()));
    assert!(asked.lock().unwrap().is_empty());
}

#[tokio::test]
async fn an_allowed_sender_gets_only_web_images_fetched() {
    let (asked, web) = counting_web();
    let keys = vec![
        "https://shop.example.com/logo.png".to_owned(),
        "http://shop.example.com/old.png".to_owned(),
        "file:///etc/passwd".to_owned(),
    ];
    let images = fetch(keys, true, no_part, web, &mut room()).await;
    let mut asked = asked.lock().unwrap().clone();
    asked.sort();
    assert_eq!(
        asked,
        [
            "http://shop.example.com/old.png",
            "https://shop.example.com/logo.png"
        ]
    );
    let file = images
        .iter()
        .find(|(key, _)| key.starts_with("file:"))
        .unwrap();
    assert!(file.1.is_empty());
}

#[tokio::test]
async fn the_web_fetch_goes_only_to_public_https_hosts() {
    let server = image_server().await;
    let keys = vec![
        format!("{}/pixel.png", server.uri()),
        "http://192.168.1.1/router.png".to_owned(),
    ];
    let images = fetch(keys, true, no_part, web_image, &mut room()).await;
    assert_eq!(images.len(), 2);
    assert!(images.iter().all(|(_, bytes)| bytes.is_empty()));
    assert!(server.received_requests().await.unwrap().is_empty());
}

#[tokio::test]
async fn parts_come_from_the_mail_whatever_the_rule() {
    let asked = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&asked);
    let part = move |key: String| {
        counter.fetch_add(1, Ordering::SeqCst);
        std::future::ready((key == "cid:logo").then(|| vec![1, 2, 3]))
    };
    let (_, web) = counting_web();
    let keys = vec!["cid:logo".into(), "data:x".into()];
    let images = fetch(keys, false, part, web, &mut room()).await;
    assert_eq!(asked.load(Ordering::SeqCst), 1);
    let logo = images.iter().find(|(key, _)| key == "cid:logo").unwrap();
    assert_eq!(logo.1, vec![1, 2, 3]);
}

#[test]
fn the_partial_file_sits_beside_the_target() {
    let partial = partial_path(Path::new("/home/alex/Downloads/Receipt.pdf")).unwrap();
    assert_eq!(partial.parent(), Some(Path::new("/home/alex/Downloads")));
    assert!(
        partial
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with(".Receipt.pdf.")
    );
}

#[tokio::test]
async fn many_images_fetch_up_to_the_cap_a_few_at_once() {
    let running = Arc::new(AtomicUsize::new(0));
    let most = Arc::new(AtomicUsize::new(0));
    let asked = Arc::new(AtomicUsize::new(0));
    let (r, m, a) = (Arc::clone(&running), Arc::clone(&most), Arc::clone(&asked));
    let web = move |_: String| {
        let (running, most, asked) = (Arc::clone(&r), Arc::clone(&m), Arc::clone(&a));
        async move {
            asked.fetch_add(1, Ordering::SeqCst);
            let now = running.fetch_add(1, Ordering::SeqCst) + 1;
            most.fetch_max(now, Ordering::SeqCst);
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            running.fetch_sub(1, Ordering::SeqCst);
            Some(vec![1])
        }
    };
    let mut keys: Vec<String> = (0..10).map(|n| format!("data:{n}")).collect();
    keys.extend((0..100).map(|n| format!("https://shop.example.com/{n}.png")));
    let images = fetch(keys, true, no_part, web, &mut room()).await;
    assert_eq!(images.len(), 110);
    assert_eq!(asked.load(Ordering::SeqCst), MAX_IMAGES);
    assert_eq!(most.load(Ordering::SeqCst), MAX_FETCHES);
    let loaded = images.iter().filter(|(_, bytes)| !bytes.is_empty()).count();
    assert_eq!(loaded, MAX_IMAGES);
}

#[tokio::test]
async fn a_file_keeps_images_while_its_budget_has_room() {
    let part = |_: String| std::future::ready(Some(vec![0; 4]));
    let (_, web) = counting_web();
    let mut budget = Budget::new(10);
    let keys = || (0..5).map(|n| format!("cid:{n}")).collect::<Vec<_>>();
    let first = fetch(keys(), false, part, web.clone(), &mut budget).await;
    let kept: usize = first.iter().map(|(_, bytes)| bytes.len()).sum();
    assert_eq!(kept, 8);
    let second = fetch(keys(), false, part, web, &mut budget).await;
    assert!(second.iter().all(|(_, bytes)| bytes.is_empty()));
}

#[tokio::test]
async fn a_spent_budget_fetches_nothing() {
    let asked = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&asked);
    let part = move |_: String| {
        counter.fetch_add(1, Ordering::SeqCst);
        std::future::ready(Some(vec![0; 4]))
    };
    let (web_asked, web) = counting_web();
    let mut budget = Budget::new(4);
    fetch(
        vec!["cid:a".into()],
        true,
        part.clone(),
        web.clone(),
        &mut budget,
    )
    .await;
    assert_eq!(asked.load(Ordering::SeqCst), 1);
    let keys = vec!["cid:b".into(), "https://shop.example.com/c.png".into()];
    let images = fetch(keys, true, part, web, &mut budget).await;
    assert_eq!(images.len(), 2);
    assert_eq!(asked.load(Ordering::SeqCst), 1);
    assert!(web_asked.lock().unwrap().is_empty());
}
