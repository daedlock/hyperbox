//! Gmail's per-user quota: the budget and the cost table that [`hyperbox_net::Limiter`] counts.
//!
//! Google gives each project a per-user quota counted per minute: 6,000 units today ("Units per
//! minute per user"; the older documented 15,000 is now "Previous quota"), and a cost for each
//! method (developers.google.com/gmail/api/reference/quota). Each account's limiter starts at
//! 80 % of it and halves its rate on every quota answer, so a project with a lower quota still
//! converges.

use hyperbox_net::Budget;
use reqwest::Method;

/// 80 % of 6,000 units a minute; a burst after a quiet time keeps a minute under 6,000.
pub const BUDGET: Budget = Budget {
    rate: 80.0,
    min_rate: 20.0,
    burst: 100.0,
};

/// The cost of one request, by method, path below `users/me` and query (Google's table of
/// 2026-05-01; `messages.get` costs three times more with the body).
pub fn cost(method: &Method, path: &[&str], query: &[(&str, &str)]) -> u32 {
    let with_body = query
        .iter()
        .any(|&(key, value)| key == "format" && matches!(value, "raw" | "full" | "html"));
    match (method, path) {
        (_, ["profile"]) => 1,
        (&Method::GET, ["labels", ..]) => 1,
        (&Method::GET, ["drafts"]) => 5,
        (&Method::GET, ["drafts", _]) if with_body => 60,
        (&Method::GET, ["drafts", _]) => 20,
        (&Method::PUT, ["drafts", _]) => 15,
        (&Method::POST, ["drafts"]) | (&Method::DELETE, ["drafts", _]) => 10,
        (_, ["history"]) => 2,
        (&Method::GET, ["messages"]) => 5,
        (&Method::GET, ["messages", _, "attachments", _]) => 20,
        (&Method::GET, ["messages", _]) if with_body => 60,
        (&Method::GET, ["messages", _]) => 20,
        (&Method::POST, ["messages", "send"]) => 100,
        (&Method::POST, ["messages"] | ["messages", "import"]) => 25,
        (&Method::POST, ["messages", "batchModify" | "batchDelete"]) => 50,
        (&Method::POST, ["messages", _, "trash"]) => 20,
        (&Method::POST, ["messages", _, "modify" | "untrash"]) => 5,
        (&Method::DELETE, ["messages", _]) => 10,
        // Anything new: the most a single message call costs.
        _ => 60,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn costs_follow_googles_table() {
        let raw = [("format", "raw")];
        let minimal = [("format", "minimal")];
        assert_eq!(cost(&Method::GET, &["messages", "abc"], &raw), 60);
        assert_eq!(cost(&Method::GET, &["messages", "abc"], &minimal), 20);
        assert_eq!(cost(&Method::GET, &["messages"], &[]), 5);
        assert_eq!(cost(&Method::GET, &["history"], &[]), 2);
        assert_eq!(cost(&Method::GET, &["profile"], &[]), 1);
        assert_eq!(cost(&Method::GET, &["labels"], &[]), 1);
        assert_eq!(cost(&Method::POST, &["messages", "send"], &[]), 100);
        assert_eq!(cost(&Method::POST, &["messages"], &[]), 25);
        assert_eq!(cost(&Method::POST, &["messages", "abc", "trash"], &[]), 20);
        assert_eq!(cost(&Method::POST, &["messages", "abc", "modify"], &[]), 5);
    }
}
