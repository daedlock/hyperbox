//! What Hyperbox writes in the tags of the Worker: that Hyperbox made it, for which address, if
//! the set-up was completed, and what a later removal must take away. No other computer and no
//! file is needed to go on with a set-up.
//!
//! The tags go in with the call that makes the Worker, and that is the first change of a set-up.
//! What Hyperbox adds to the domain is written just before it is added, so an interruption leaves
//! nothing without its mark, and what the person added has none. A removal must still look: after
//! an interruption between the two, a mark says only what Hyperbox was about to add.
//!
//! The state has the word of the set-up that wrote it. A set-up that finds another word stops:
//! another computer went on with the mailbox, and gave it another password. A removal writes its own
//! word too, so a set-up that still runs stops.
//!
//! Cloudflare takes 8 tags of at most 1,024 characters, without `,` and `&`.

const OURS: &str = "hyperbox-mailbox";
const ADDRESS: &str = "hyperbox-address=";
const STATE: &str = "hyperbox-state=";
const ADDED: &str = "hyperbox-added=";
const COMPLETE: &str = "complete";
const SETTING_UP: &str = "setting-up";
const REMOVING: &str = "removing";

/// What Hyperbox does with the mailbox, or did last.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub(crate) enum State {
    /// The set-up was completed: the mailbox is in use.
    Complete,
    /// Also when it stopped part-way.
    #[default]
    SettingUp,
    /// The person said yes to the end of the mailbox. Only a removal goes on with it.
    Removing,
}

/// A DMARC record that is there because of Hyperbox.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Dmarc {
    /// `v=DMARC1; p=none;`, which Hyperbox adds itself.
    None,
    /// `v=DMARC1; p=reject;`, which Cloudflare adds with the sending domain, and leaves there
    /// when the sending domain goes.
    Reject,
}

/// What Hyperbox added to the domain.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Added {
    pub dmarc: Option<Dmarc>,
    pub sending: bool,
    pub routing: bool,
    /// The record with which a mail app finds the mailbox.
    pub discovery: bool,
}

impl Added {
    /// Also what `later` adds.
    pub fn and(self, later: Added) -> Added {
        Added {
            dmarc: later.dmarc.or(self.dmarc),
            sending: self.sending || later.sending,
            routing: self.routing || later.routing,
            discovery: self.discovery || later.discovery,
        }
    }

    /// Only what is not in `gone`.
    pub fn without(self, gone: Added) -> Added {
        Added {
            dmarc: self.dmarc.filter(|_| gone.dmarc.is_none()),
            sending: self.sending && !gone.sending,
            routing: self.routing && !gone.routing,
            discovery: self.discovery && !gone.discovery,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Marks {
    pub state: State,
    /// The random word of the set-up or removal that has the mailbox, or that completed it.
    pub run: String,
    pub added: Added,
}

impl Marks {
    /// The address of the mailbox that the Worker is, when its tags name one.
    pub fn address(tags: &[String]) -> Option<&str> {
        tags.iter().find_map(|t| t.strip_prefix(ADDRESS))
    }

    /// `None` when Hyperbox did not make the Worker for `address`.
    pub fn read(tags: &[String], address: &str) -> Option<Marks> {
        let value = |name: &str| tags.iter().find_map(|t| t.strip_prefix(name));
        if !tags.iter().any(|t| t == OURS) || value(ADDRESS) != Some(address) {
            return None;
        }
        let mut added = Added::default();
        for word in value(ADDED).unwrap_or_default().split('+') {
            match word {
                "dmarc-none" => added.dmarc = Some(Dmarc::None),
                "dmarc-reject" => added.dmarc = Some(Dmarc::Reject),
                "sending" => added.sending = true,
                "routing" => added.routing = true,
                "discovery" => added.discovery = true,
                _ => {}
            }
        }
        let state = value(STATE).unwrap_or_default();
        let (state, run) = state.split_once(':').unwrap_or((state, ""));
        Some(Marks {
            state: match state {
                COMPLETE => State::Complete,
                REMOVING => State::Removing,
                _ => State::SettingUp,
            },
            run: run.to_owned(),
            added,
        })
    }

    /// The tags of the Worker with these marks. A tag that the person added stays.
    pub fn write(&self, tags: &[String], address: &str) -> Vec<String> {
        let words: Vec<&str> = [
            self.added.dmarc.map(|d| match d {
                Dmarc::None => "dmarc-none",
                Dmarc::Reject => "dmarc-reject",
            }),
            self.added.sending.then_some("sending"),
            self.added.routing.then_some("routing"),
            self.added.discovery.then_some("discovery"),
        ]
        .into_iter()
        .flatten()
        .collect();
        let state = match self.state {
            State::Complete => COMPLETE,
            State::SettingUp => SETTING_UP,
            State::Removing => REMOVING,
        };
        let mut out = vec![
            OURS.to_owned(),
            format!("{ADDRESS}{address}"),
            format!("{STATE}{state}:{}", self.run),
        ];
        if !words.is_empty() {
            out.push(format!("{ADDED}{}", words.join("+")));
        }
        out.extend(tags.iter().filter(|t| !is_mark(t)).cloned());
        out
    }
}

fn is_mark(tag: &str) -> bool {
    tag == OURS || [ADDRESS, STATE, ADDED].iter().any(|m| tag.starts_with(m))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_come_back_as_they_were_written() {
        let person = ["my-team".to_owned()];
        for dmarc in [None, Some(Dmarc::None), Some(Dmarc::Reject)] {
            for flags in 0..32 {
                let marks = Marks {
                    state: match flags {
                        16.. => State::Removing,
                        _ if flags & 1 != 0 => State::Complete,
                        _ => State::SettingUp,
                    },
                    run: "a1B2".into(),
                    added: Added {
                        dmarc,
                        sending: flags & 2 != 0,
                        routing: flags & 4 != 0,
                        discovery: flags & 8 != 0,
                    },
                };
                let tags = marks.write(&person, "me@example.com");
                assert_eq!(Marks::read(&tags, "me@example.com").as_ref(), Some(&marks));
                assert_eq!(Marks::read(&tags, "you@example.com"), None);
                assert_eq!(Marks::address(&tags), Some("me@example.com"));
                assert!(tags.contains(&person[0]) && tags.len() <= 8);
                assert!(tags.iter().all(|t| !t.contains([',', '&'])));
                // Written again, no mark is there twice.
                assert_eq!(marks.write(&tags, "me@example.com"), tags);
            }
        }
    }

    /// A set-up that goes on can add one part again, and the marks of the others stay.
    #[test]
    fn what_was_added_before_stays_marked() {
        let all = Added {
            dmarc: Some(Dmarc::None),
            sending: true,
            routing: true,
            discovery: true,
        };
        assert_eq!(all.and(Added::default()), all);
        assert_eq!(Added::default().and(all), all);
        assert_eq!(all.without(Added::default()), all);
        assert_eq!(all.without(all), Added::default());
    }

    #[test]
    fn a_worker_without_the_mark_is_not_ours() {
        let tags = |list: &[&str]| list.iter().map(|t| t.to_string()).collect::<Vec<_>>();
        for other in [
            &[][..],
            &["hyperbox-address=me@example.com", "hyperbox-state=complete"],
            &["hyperbox-mailbox"],
            &["hyperbox-mailbox", "hyperbox-address=me@example.com.org"],
        ] {
            assert_eq!(Marks::read(&tags(other), "me@example.com"), None);
        }
        // An unknown state is not complete.
        for (state, expected) in [
            ("x", State::SettingUp),
            ("setting-up:x", State::SettingUp),
            ("complete", State::Complete),
            ("removing:x", State::Removing),
        ] {
            let state = format!("hyperbox-state={state}");
            let own = tags(&[
                "hyperbox-mailbox",
                "hyperbox-address=me@example.com",
                &state,
            ]);
            let marks = Marks::read(&own, "me@example.com").unwrap();
            assert_eq!(marks.state, expected, "{state}");
        }
    }
}
