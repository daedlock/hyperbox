//! The ids that agents see: short, with a type prefix, never a provider's remote id.

use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Id {
    Account(i64),
    Thread(i64),
    Message(i64),
    Folder(i64),
    Calendar(i64),
    Event(i64),
    /// A Draft's key (a UUID) in the composer's drafts.
    Draft(String),
    /// A line of Recent activity; its write can be undone by this id.
    Activity(i64),
}

impl Id {
    fn prefix(&self) -> &'static str {
        match self {
            Id::Account(_) => "acc_",
            Id::Thread(_) => "thr_",
            Id::Message(_) => "msg_",
            Id::Folder(_) => "fld_",
            Id::Calendar(_) => "cal_",
            Id::Event(_) => "evt_",
            Id::Draft(_) => "drf_",
            Id::Activity(_) => "act_",
        }
    }

    pub fn parse(text: &str) -> Option<Id> {
        let (prefix, rest) = text.split_at_checked(4)?;
        if prefix == "drf_" {
            let valid = rest.len() == 36 && rest.chars().all(|c| c.is_ascii_hexdigit() || c == '-');
            return valid.then(|| Id::Draft(rest.to_ascii_lowercase()));
        }
        let n: i64 = rest.parse().ok().filter(|&n| n > 0)?;
        Some(match prefix {
            "acc_" => Id::Account(n),
            "thr_" => Id::Thread(n),
            "msg_" => Id::Message(n),
            "fld_" => Id::Folder(n),
            "cal_" => Id::Calendar(n),
            "evt_" => Id::Event(n),
            "act_" => Id::Activity(n),
            _ => return None,
        })
    }
}

impl fmt::Display for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.prefix())?;
        match self {
            Id::Draft(key) => f.write_str(key),
            Id::Account(n)
            | Id::Thread(n)
            | Id::Message(n)
            | Id::Folder(n)
            | Id::Calendar(n)
            | Id::Event(n)
            | Id::Activity(n) => write!(f, "{n}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_round_trip_and_bad_ones_are_none() {
        for id in [
            Id::Thread(12),
            Id::Account(1),
            Id::Event(9),
            Id::Draft("0b5e8c1e-6a0e-4d55-9a49-1c1b1c1b1c1b".into()),
        ] {
            assert_eq!(Id::parse(&id.to_string()), Some(id));
        }
        for bad in [
            "thr_",
            "thr_-1",
            "thr_0",
            "xyz_1",
            "drf_nope",
            "t",
            "thr_1 OR 1=1",
        ] {
            assert_eq!(Id::parse(bad), None, "{bad}");
        }
    }
}
