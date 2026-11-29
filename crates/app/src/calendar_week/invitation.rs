//! Prepare stored descriptions for the details card. Never render an invitation as rich text.
use hyperbox_core::contract::calendar::RoomState;
use hyperbox_store::calendar::Details;
use lol_html::{RewriteStrSettings, element, html_content::ContentType, rewrite_str};
use serde::Serialize;
use url::Url;

/// What the details card shows of an event's meeting.
#[derive(Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub(super) struct Presentation {
    /// The link to join: the provider's video room, else a known meeting link in the location
    /// or the notes.
    join_url: String,
    meeting_provider: &'static str,
    invitation_details: String,
    /// The provider is still making the Meet room, or could not make it.
    meet_pending: bool,
    meet_failed: bool,
}

fn https(raw: &str) -> Option<Url> {
    let url = Url::parse(raw).ok()?;
    (url.scheme() == "https"
        && url.host_str().is_some()
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && !raw
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || c == '\\'))
    .then_some(url)
}

fn provider(url: &Url) -> Option<&'static str> {
    let host = url.host_str()?;
    let path = url.path().trim_end_matches('/');
    let mut segments = path.trim_start_matches('/').split('/');
    let first = segments.next()?;
    let second = segments.next().unwrap_or("");
    let domain =
        |root: &str| host == root || host.strip_suffix(root).is_some_and(|s| s.ends_with('.'));
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit());
    if (domain("zoom.us") || domain("zoomgov.com") || domain("zoom.com"))
        && ((matches!(first, "j" | "s" | "w") && digits(second))
            || (first == "my" && !second.is_empty())
            || (first == "wc" && second == "join" && segments.next().is_some_and(digits)))
    {
        Some("Zoom")
    } else if matches!(
        host,
        "teams.microsoft.com" | "teams.live.com" | "teams.cloud.microsoft" | "teams.microsoft.us"
    ) && ((path.starts_with("/l/meetup-join/") && path.len() > "/l/meetup-join/".len())
        || (first == "meet" && digits(second)))
    {
        Some("Microsoft Teams")
    } else if host == "meet.google.com"
        && ((first.split('-').map(str::len).eq([3, 4, 3])
            && first.bytes().all(|b| b == b'-' || b.is_ascii_lowercase()))
            || (first == "lookup" && !second.is_empty()))
    {
        Some("Google Meet")
    } else if domain("webex.com")
        && ((matches!(first, "meet" | "join") && !second.is_empty())
            || (path.ends_with("/j.php")
                && url.query_pairs().any(|(k, v)| k == "MTID" && !v.is_empty())))
    {
        Some("Webex")
    } else if host == "meet.jit.si"
        && !first.is_empty()
        && !matches!(
            first,
            "static" | "images" | "external_api.js" | "robots.txt" | "terms" | "privacy"
        )
    {
        Some("Jitsi")
    } else {
        None
    }
}

fn urls(text: &str) -> impl Iterator<Item = &str> {
    // A URL is one token. Never promote a trusted URL embedded in another host's path or query.
    text.split(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '\''))
        .map(|s| {
            s.trim_start_matches(['(', '['])
                .trim_end_matches(['.', ',', ';', ')', ']'])
        })
        .filter(|s| {
            s.get(..8)
                .is_some_and(|scheme| scheme.eq_ignore_ascii_case("https://"))
        })
}

fn meeting_in(text: &str) -> Option<(Url, &'static str)> {
    urls(text).find_map(|candidate| {
        let url = https(candidate)?;
        let name = provider(&url)?;
        Some((url, name))
    })
}

/// Retain anchor destinations in the text the user may expand. This also lets a join link
/// whose visible label is just "Click here" participate in the same URL checks as plain text.
fn plain_notes(notes: &str) -> String {
    if !notes
        .as_bytes()
        .windows(2)
        .any(|s| s[0] == b'<' && s[1].is_ascii_alphabetic())
    {
        return notes.trim().to_owned();
    }
    let enriched = rewrite_str(
        notes,
        RewriteStrSettings {
            element_content_handlers: vec![element!("a[href]", |el| {
                if let Some(link) = el.get_attribute("href") {
                    let link = hyperbox_mime::decode_entities(&link);
                    if https(&link).is_some() {
                        el.after(&format!(" ({link})"), ContentType::Text);
                    }
                }
                Ok(())
            })],
            ..Default::default()
        },
    );
    hyperbox_store::html_to_plain(enriched.as_deref().unwrap_or(notes))
        .trim()
        .to_owned()
}

fn invitation_line(line: &str) -> bool {
    let lower = line.trim().to_ascii_lowercase();
    [
        "join zoom meeting",
        "join the zoom meeting",
        "microsoft teams meeting",
        "microsoft teams need help",
        "join microsoft teams meeting",
        "join the meeting now",
        "join webex",
        "join from the meeting link",
        "join with google meet",
        "join by phone",
        "one tap mobile",
        "meeting id:",
        "passcode:",
        "dial-in:",
        "dial in:",
    ]
    .iter()
    .any(|s| lower.starts_with(s))
        || lower.contains("is inviting you to a scheduled zoom meeting")
}

/// Mutates only the temporary row read for this week. The cache retains the provider's input.
/// The join link of an invitation from mail (HB-266): a known meeting link in its URL, its
/// location or its notes, with the meeting's name ("Google Meet").
pub(crate) fn meeting(url: &str, location: &str, notes: &str) -> Option<(String, &'static str)> {
    https(url)
        .and_then(|u| Some((provider(&u)?, u)))
        .map(|(name, u)| (u, name))
        .or_else(|| meeting_in(location))
        .or_else(|| meeting_in(&plain_notes(notes)))
        .map(|(u, name)| (u.to_string(), name))
}

pub(super) fn prepare(details: &mut Details) -> Presentation {
    let notes = plain_notes(&details.notes);
    let room = details.conference.as_ref();
    let mut display = Presentation {
        meet_pending: room.is_some_and(|r| r.state == RoomState::Pending),
        meet_failed: room.is_some_and(|r| r.state == RoomState::Failed),
        ..Presentation::default()
    };
    let link = room
        .and_then(|r| r.url())
        .and_then(https)
        .map(|u| {
            let name = provider(&u).unwrap_or("");
            (u, name)
        })
        .or_else(|| meeting_in(&details.location))
        .or_else(|| meeting_in(&notes));
    let Some((url, name)) = link else {
        details.notes = notes;
        return display;
    };
    display.join_url = url.to_string();
    display.meeting_provider = name;
    let location_link = urls(&details.location).find(|token| https(token).as_ref() == Some(&url));
    if let Some(token) = location_link {
        details.location = details
            .location
            .replacen(token, "", 1)
            .trim_matches(|c: char| c.is_whitespace() || "(),;·–-".contains(c))
            .to_owned();
    }
    let mut summary = Vec::new();
    let mut folded = false;
    for line in notes.lines() {
        if invitation_line(line) {
            folded = true;
            break;
        }
        // Preserve useful prose sharing a line with the join URL; fold subsequent dial-in details.
        if let Some((prefix, _)) = urls(line)
            .find(|token| https(token).as_ref() == Some(&url))
            .and_then(|token| line.split_once(token))
        {
            let prefix =
                prefix.trim_end_matches(|c: char| c.is_whitespace() || ":(<-–".contains(c));
            if !prefix.is_empty()
                && !matches!(
                    prefix.to_ascii_lowercase().as_str(),
                    "join" | "join here" | "click here" | "meeting link" | "join meeting"
                )
            {
                summary.push(prefix);
            }
            folded = true;
            break;
        }
        summary.push(line);
    }
    if folded {
        details.notes = summary
            .join("\n")
            .trim_end_matches(|c: char| c.is_whitespace() || matches!(c, '_' | '-'))
            .to_owned();
        display.invitation_details = notes;
    } else {
        details.notes = notes;
    }
    display
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_meeting_paths_only() {
        for (url, expected) in [
            ("https://work.zoom.us/j/123456789?pwd=opaque", "Zoom"),
            ("https://zoom.us/my/team", "Zoom"),
            (
                "https://teams.microsoft.com/l/meetup-join/19%3ameeting%40thread.v2/0",
                "Microsoft Teams",
            ),
            (
                "https://teams.live.com/meet/123456?p=opaque",
                "Microsoft Teams",
            ),
            ("https://meet.google.com/abc-defg-hij", "Google Meet"),
            ("https://acme.webex.com/acme/j.php?MTID=opaque", "Webex"),
            ("https://acme.webex.com/meet/alex", "Webex"),
            ("https://meet.jit.si/OneRoom", "Jitsi"),
        ] {
            assert_eq!(meeting_in(url).unwrap().1, expected, "{url}");
        }
        for url in [
            "https://zoom.us.attacker.test/j/12345",
            "https://fakezoom.us/j/12345",
            "https://somewhere.test/?url=https://zoom.us/j/1",
            "https://zoom.us@attacker.test/j/12345",
            "https://name@zoom.us/j/12345",
            "http://zoom.us/j/12345",
            "https://zoom.us:8443/j/12345",
            "https://teams.microsoft.com/docs/start",
            "https://support.zoom.us/hc/en-us",
            "https://meet.google.com/about",
            "https://www.webex.com/learn",
            "https://meet.jit.si/static/help",
            "https://docs.google.com/document/d/abc",
        ] {
            assert!(meeting_in(url).is_none(), "{url}");
        }
    }

    #[test]
    fn agenda_and_invitation_survive_html_conversion_and_existing_plain_caches() {
        let mut details = Details {
            location: "Room A".into(),
            notes: "<p>Review the plan.</p><p><a href='https://work.zoom.us/j/123?pwd=a&amp;x=b'>Join Zoom Meeting</a></p><p>Meeting ID: 123</p>".into(),
            ..Default::default()
        };
        let display = prepare(&mut details);
        assert_eq!(display.meeting_provider, "Zoom");
        assert_eq!(display.join_url, "https://work.zoom.us/j/123?pwd=a&x=b");
        assert_eq!(details.location, "Room A");
        assert_eq!(details.notes, "Review the plan.");
        assert!(display.invitation_details.contains("Meeting ID: 123"));
        assert!(display.invitation_details.contains("pwd=a&x=b"));
        let mut legacy = Details {
            location: display.join_url.clone(),
            notes: display.invitation_details.clone(),
            ..Default::default()
        };
        let first = display;
        let display = prepare(&mut legacy);
        assert_eq!(display.join_url, first.join_url);
        assert!(legacy.location.is_empty());
        assert_eq!(legacy.notes, details.notes);
        assert_eq!(display.meeting_provider, "Zoom");
    }
}
