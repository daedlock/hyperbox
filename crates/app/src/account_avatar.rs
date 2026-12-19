//! Account photo storage and Gravatar fetch: normalizes user-chosen or fetched images to a
//! 96 px square PNG in `<profile>/cache/account-avatars/` and stores `{ "file", "active" }` in
//! `account.settings["avatar"]`.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use hyperbox_core::contract::Error;
use hyperbox_core::contract::model::{Account, AccountId};
use reqwest::{Client, StatusCode};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use url::Url;

const MAX_FILE_BYTES: u64 = 10 * 1024 * 1024;
const MAX_REMOTE_BYTES: usize = 2 * 1024 * 1024;
const GRAVATAR_BASE_URL: &str = "https://gravatar.com/avatar";
const CACHE_SUBDIR: &str = "cache/account-avatars";

/// Directory under `profile_dir` where normalized account photo PNGs are kept.
pub fn cache_dir(profile_dir: &Path) -> PathBuf {
    profile_dir.join(CACHE_SUBDIR)
}

fn file_url_if_exists(dir: &Path, name: &str) -> String {
    if name.is_empty() || name.contains('/') || name.contains('\\') || name.contains("..") {
        return String::new();
    }
    let full = dir.join(name);
    if !full.is_file() {
        return String::new();
    }
    Url::from_file_path(&full)
        .map(|u| u.to_string())
        .unwrap_or_default()
}

/// Returns `(active_avatar_url, saved_avatar_url)` for `account`.
/// `active_avatar_url` is non-empty only when the photo is the account's currently chosen mark;
/// `saved_avatar_url` stays non-empty while a stored photo exists so the picker can switch back.
pub fn urls(account: &Account, profile_dir: Option<&Path>) -> (String, String) {
    let val = &account.settings["avatar"];
    // Legacy data-URI string written by earlier dev builds: still renders until replaced.
    if let Some(uri) = val.as_str() {
        if uri.starts_with("data:image/png;base64,") {
            return (uri.to_string(), uri.to_string());
        }
        return (String::new(), String::new());
    }
    let Some(obj) = val.as_object() else {
        return (String::new(), String::new());
    };
    let Some(file) = obj.get("file").and_then(Value::as_str) else {
        return (String::new(), String::new());
    };
    let Some(dir) = profile_dir.map(cache_dir) else {
        return (String::new(), String::new());
    };
    let url = file_url_if_exists(&dir, file);
    if url.is_empty() {
        return (String::new(), String::new());
    }
    let active = obj.get("active").and_then(Value::as_bool).unwrap_or(true);
    if active {
        (url.clone(), url)
    } else {
        (String::new(), url)
    }
}

/// Saved filename in `settings["avatar"]`, if any.
pub fn saved_file(settings: &Value) -> Option<&str> {
    settings["avatar"]["file"]
        .as_str()
        .filter(|s| !s.is_empty() && !s.contains('/') && !s.contains('\\') && !s.contains(".."))
}

/// Returns `settings` with `avatar` pointing to `file` and marked active.
pub fn with_avatar_file(settings: &Value, file: &str) -> Value {
    let mut settings = settings.clone();
    if !settings.is_object() {
        settings = json!({});
    }
    settings["avatar"] = json!({ "file": file, "active": true });
    settings
}

/// Marks the stored photo active or inactive while keeping the file for switching back.
pub fn with_avatar_active(settings: &Value, active: bool) -> Value {
    let mut settings = settings.clone();
    if let Some(obj) = settings.get_mut("avatar").and_then(Value::as_object_mut) {
        obj.insert("active".into(), Value::Bool(active));
    } else if !active && settings.get("avatar").is_some_and(Value::is_string) {
        if let Some(map) = settings.as_object_mut() {
            map.remove("avatar");
        }
    }
    settings
}

/// Removes `avatar` from `settings`.
pub fn without_avatar(settings: &Value) -> Value {
    let mut settings = settings.clone();
    if let Some(map) = settings.as_object_mut() {
        map.remove("avatar");
    }
    settings
}

/// Deletes an old cached photo file if present.
pub fn remove_cached_file(profile_dir: &Path, file: &str) {
    if file.is_empty() || file.contains('/') || file.contains('\\') || file.contains("..") {
        return;
    }
    let _ = fs::remove_file(cache_dir(profile_dir).join(file));
}

fn write_png(profile_dir: &Path, account_id: AccountId, png: &[u8]) -> Result<String, Error> {
    let dir = cache_dir(profile_dir);
    fs::create_dir_all(&dir)
        .map_err(|_| Error::Invalid("Hyperbox could not save the account photo.".into()))?;
    let digest = Sha256::digest(png);
    let tag: String = digest.iter().take(4).map(|b| format!("{b:02x}")).collect();
    let filename = format!("account-{}-{tag}.png", account_id.0);
    let tmp = dir.join(format!("{filename}.tmp"));
    let target = dir.join(&filename);
    fs::write(&tmp, png)
        .and_then(|()| fs::rename(&tmp, &target))
        .map_err(|_| {
            let _ = fs::remove_file(&tmp);
            Error::Invalid("Hyperbox could not save the account photo.".into())
        })?;
    Ok(filename)
}

/// Loads a local PNG, JPEG or WebP file, normalizes it to a 96 px square PNG in the profile
/// cache folder, and returns the cache filename.
pub fn save_from_file(
    profile_dir: &Path,
    account_id: AccountId,
    path: &Path,
) -> Result<String, Error> {
    let meta = fs::metadata(path)
        .map_err(|_| Error::Invalid("Hyperbox could not read the selected image.".into()))?;
    if meta.len() == 0 || meta.len() > MAX_FILE_BYTES {
        return Err(Error::Invalid("Choose an image smaller than 10 MB.".into()));
    }
    let bytes = fs::read(path)
        .map_err(|_| Error::Invalid("Hyperbox could not read the selected image.".into()))?;
    let png = hyperbox_avatars::account_thumbnail(&bytes)
        .ok_or_else(|| Error::Invalid("Hyperbox supports PNG, JPEG and WebP images.".into()))?;
    write_png(profile_dir, account_id, &png)
}

fn http_client() -> Result<Client, Error> {
    Client::builder()
        .timeout(Duration::from_secs(8))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| Error::Invalid("Hyperbox could not start the network client.".into()))
}

async fn download_gravatar(client: &Client, url: Url) -> Result<Option<Vec<u8>>, Error> {
    let mut response = client
        .get(url)
        .send()
        .await
        .map_err(|_| Error::Offline("Hyperbox could not reach Gravatar.".into()))?;
    if response.status() != StatusCode::OK {
        return Ok(None);
    }
    if response
        .content_length()
        .is_some_and(|n| n > MAX_REMOTE_BYTES as u64)
    {
        return Ok(None);
    }
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| Error::Offline("Hyperbox could not read the photo from Gravatar.".into()))?
    {
        if chunk.len() > MAX_REMOTE_BYTES - body.len() {
            return Ok(None);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(Some(body))
}

async fn fetch_gravatar_from_base(
    base_url: &str,
    profile_dir: &Path,
    account_id: AccountId,
    address: &str,
) -> Result<Option<String>, Error> {
    let normalized = address.trim().to_lowercase();
    if normalized.is_empty() || !normalized.contains('@') {
        return Ok(None);
    }
    let client = http_client()?;
    let digest = format!("{:x}", Sha256::digest(normalized.as_bytes()));
    let Ok(url) = Url::parse(&format!("{base_url}/{digest}?s=192&r=g&d=404")) else {
        return Ok(None);
    };
    let Some(bytes) = download_gravatar(&client, url).await? else {
        return Ok(None);
    };
    let Some(png) = hyperbox_avatars::account_thumbnail(&bytes) else {
        return Ok(None);
    };
    let profile_dir = profile_dir.to_path_buf();
    let filename = tokio::task::spawn_blocking(move || write_png(&profile_dir, account_id, &png))
        .await
        .map_err(|_| Error::Invalid("Hyperbox could not save the account photo.".into()))??;
    Ok(Some(filename))
}

/// Fetches the account's photo from Gravatar using the SHA-256 hash of its address and saves the
/// normalized PNG in `profile_dir`.
pub async fn fetch_gravatar(
    profile_dir: &Path,
    account_id: AccountId,
    address: &str,
) -> Result<Option<String>, Error> {
    fetch_gravatar_from_base(GRAVATAR_BASE_URL, profile_dir, account_id, address).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    // Minimal valid 1x1 red PNG (67 bytes).
    const SAMPLE_PNG: &[u8] = &[
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90,
        0x77, 0x53, 0xDE, 0x00, 0x00, 0x00, 0x0C, 0x49, 0x44, 0x41, 0x54, 0x08, 0xD7, 0x63, 0xF8,
        0xCF, 0xC0, 0x00, 0x00, 0x03, 0x01, 0x01, 0x00, 0x18, 0xDD, 0x8D, 0xB0, 0x00, 0x00, 0x00,
        0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];

    /// Builds a PNG header declaring `width x height` (for testing dimension limits without
    /// allocating a real 16k x 16k bitmap).
    fn png_header_with_dimensions(width: u32, height: u32) -> Vec<u8> {
        let mut out = SAMPLE_PNG.to_vec();
        out[16..20].copy_from_slice(&width.to_be_bytes());
        out[20..24].copy_from_slice(&height.to_be_bytes());
        out
    }

    #[test]
    fn settings_helpers_toggle_active_and_remove_cleanly() {
        let base = json!({ "icon": { "name": "house", "path": "M0 0" } });
        let saved = with_avatar_file(&base, "account-1-deadbeef.png");
        assert_eq!(saved["avatar"]["file"], "account-1-deadbeef.png");
        assert_eq!(saved["avatar"]["active"], true);
        assert_eq!(saved["icon"]["name"], "house");

        let inactive = with_avatar_active(&saved, false);
        assert_eq!(inactive["avatar"]["file"], "account-1-deadbeef.png");
        assert_eq!(inactive["avatar"]["active"], false);

        let reactivated = with_avatar_active(&inactive, true);
        assert_eq!(reactivated["avatar"]["active"], true);

        let cleared = without_avatar(&reactivated);
        assert!(cleared.get("avatar").is_none());
        assert_eq!(cleared["icon"]["name"], "house");
    }

    #[test]
    fn decode_limits_reject_oversized_truncated_empty_and_gif() {
        // 16k x 16k PNG exceeds the 8192 px limit.
        let huge = png_header_with_dimensions(16_384, 16_384);
        assert!(hyperbox_avatars::account_thumbnail(&huge).is_none());

        // 0 x 0 PNG is rejected.
        let zero = png_header_with_dimensions(0, 0);
        assert!(hyperbox_avatars::account_thumbnail(&zero).is_none());

        // Truncated PNG is rejected.
        assert!(hyperbox_avatars::account_thumbnail(&SAMPLE_PNG[..24]).is_none());

        // Empty and GIF bytes are rejected.
        assert!(hyperbox_avatars::account_thumbnail(b"").is_none());
        assert!(
            hyperbox_avatars::account_thumbnail(b"GIF89a\x01\x00\x01\x00\x00\x00\x00;").is_none()
        );

        // Valid 1x1 PNG scales cleanly to a 96x96 PNG.
        let thumb = hyperbox_avatars::account_thumbnail(SAMPLE_PNG).expect("1x1 PNG should decode");
        assert!(thumb.starts_with(&[0x89, b'P', b'N', b'G']));
    }

    #[test]
    fn save_from_file_writes_cached_png_and_rejects_missing_file() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("photo.png");
        fs::write(&src, SAMPLE_PNG).unwrap();

        let filename = save_from_file(dir.path(), AccountId(7), &src).unwrap();
        assert!(filename.starts_with("account-7-"));
        assert!(filename.ends_with(".png"));
        assert!(cache_dir(dir.path()).join(&filename).is_file());

        assert!(save_from_file(dir.path(), AccountId(7), Path::new("/no/such/file.png")).is_err());
    }

    #[tokio::test]
    async fn fetch_gravatar_handles_ok_404_redirect_oversize_and_bad_body() {
        let dir = tempfile::tempdir().unwrap();
        let server = MockServer::start().await;
        let addr = "alex@example.com";
        let digest = format!("{:x}", Sha256::digest(addr.as_bytes()));

        // 1. 404 -> Ok(None)
        Mock::given(method("GET"))
            .and(path(format!("/{digest}")))
            .respond_with(ResponseTemplate::new(404))
            .up_to_n_times(1)
            .mount(&server)
            .await;
        assert_eq!(
            fetch_gravatar_from_base(&server.uri(), dir.path(), AccountId(1), addr)
                .await
                .unwrap(),
            None
        );

        // 2. 302 redirect -> never followed, returns Ok(None)
        Mock::given(method("GET"))
            .and(path(format!("/{digest}")))
            .respond_with(
                ResponseTemplate::new(302)
                    .insert_header("location", format!("{}/elsewhere.png", server.uri())),
            )
            .up_to_n_times(1)
            .mount(&server)
            .await;
        assert_eq!(
            fetch_gravatar_from_base(&server.uri(), dir.path(), AccountId(1), addr)
                .await
                .unwrap(),
            None
        );

        // 3. Oversize response -> Ok(None)
        let big = vec![0u8; MAX_REMOTE_BYTES + 1];
        Mock::given(method("GET"))
            .and(path(format!("/{digest}")))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(big))
            .up_to_n_times(1)
            .mount(&server)
            .await;
        assert_eq!(
            fetch_gravatar_from_base(&server.uri(), dir.path(), AccountId(1), addr)
                .await
                .unwrap(),
            None
        );

        // 4. Corrupt/JSON body -> Ok(None)
        Mock::given(method("GET"))
            .and(path(format!("/{digest}")))
            .respond_with(ResponseTemplate::new(200).set_body_string("{\"not\":\"an image\"}"))
            .up_to_n_times(1)
            .mount(&server)
            .await;
        assert_eq!(
            fetch_gravatar_from_base(&server.uri(), dir.path(), AccountId(1), addr)
                .await
                .unwrap(),
            None
        );

        // 5. Valid PNG -> saved to cache and returned
        Mock::given(method("GET"))
            .and(path(format!("/{digest}")))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(SAMPLE_PNG))
            .up_to_n_times(1)
            .mount(&server)
            .await;
        let saved = fetch_gravatar_from_base(&server.uri(), dir.path(), AccountId(1), addr)
            .await
            .unwrap()
            .expect("valid PNG should save");
        assert!(cache_dir(dir.path()).join(&saved).is_file());
    }
}
