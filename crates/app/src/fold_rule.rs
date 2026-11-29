//! `FoldRule` (QML singleton): which Messages of a long thread show and which fold into a
//! ThreadFold row (HB-147, `product/journeys/reading.md` R11, ThreadFold README "What folds").
//! The reader runs the rule when a thread opens and keeps the plan until you leave the thread
//! (`ReaderState`); a later call with that plan as `frozen` only adds new mail and drops deleted
//! Messages, so a Message you can see never folds.

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        type FoldRule = super::FoldRuleRust;

        /// The plan for a thread, as JSON: see [`super::Input`] and [`super::Plan`]. Bad input
        /// gives an empty string, and the reader then shows every Message.
        #[qinvokable]
        #[cxx_name = "plan"]
        fn plan(self: &FoldRule, input: &QString) -> QString;
    }
}

use std::collections::{HashMap, HashSet};

use cxx_qt_lib::QString;
use serde::{Deserialize, Serialize};

/// A thread of this many Messages or more folds; a shorter thread shows every Message.
pub const THRESHOLD: usize = 6;
/// A run of this many read Messages or more between two shown Messages folds; a run of 1 or 2
/// shows as rows (a 40 px fold saves nothing over one 59 px row).
pub const MIN_RUN: usize = 3;
/// The newest unread Messages that open; older unread ones are collapsed rows with the dot.
pub const OPEN_UNREAD: usize = 3;

#[derive(Default)]
pub struct FoldRuleRust;

impl qobject::FoldRule {
    fn plan(&self, input: &QString) -> QString {
        QString::from(plan_json(&input.to_string()).as_str())
    }
}

/// [`plan`] from JSON to JSON; empty for input that is not an [`Input`].
pub fn plan_json(input: &str) -> String {
    serde_json::from_str::<Input>(input)
        .ok()
        .and_then(|input| serde_json::to_string(&plan(&input)).ok())
        .unwrap_or_default()
}

/// One Message of the thread, oldest first.
#[derive(Debug, Clone, Deserialize)]
pub struct Message {
    pub id: i64,
    pub unread: bool,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Input {
    pub messages: Vec<Message>,
    /// Search matches, when the thread opens from a search: they show, open.
    pub matches: Vec<i64>,
    /// The Message with your draft reply under it: it shows, open.
    pub draft: Option<i64>,
    /// Messages you unfolded on an earlier visit (`ReaderState` keeps them for the recent
    /// threads): they show, as rows.
    pub unfolded: Vec<i64>,
    /// The plan of this visit: given, the rule does not run again.
    pub frozen: Option<Plan>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Item {
    Message {
        id: i64,
    },
    /// The folded Messages, oldest first.
    Fold {
        ids: Vec<i64>,
    },
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Plan {
    /// The stack in thread order.
    pub items: Vec<Item>,
    /// The Messages that start open.
    pub open: Vec<i64>,
    /// Collapsed rows that were unread when the thread opened: they keep the unread dot until
    /// you leave the thread.
    pub unread: Vec<i64>,
    /// Rows that came from a fold, on this visit or an earlier one: they download their body
    /// only when you open them (R11).
    #[serde(default)]
    pub rows: Vec<i64>,
}

pub fn plan(input: &Input) -> Plan {
    match &input.frozen {
        Some(frozen) => refresh(frozen, &input.messages),
        None => fresh(input),
    }
}

/// The rule, when the thread opens.
fn fresh(input: &Input) -> Plan {
    let messages = &input.messages;
    let unread: Vec<i64> = messages.iter().filter(|m| m.unread).map(|m| m.id).collect();
    let newest = messages.last().map(|m| m.id);
    if messages.len() < THRESHOLD {
        return Plan {
            items: messages
                .iter()
                .map(|m| Item::Message { id: m.id })
                .collect(),
            open: messages
                .iter()
                .filter(|m| m.unread || Some(m.id) == newest)
                .map(|m| m.id)
                .collect(),
            unread: Vec::new(),
            rows: Vec::new(),
        };
    }
    let first = messages[0].id;
    let open_unread: HashSet<i64> = unread.iter().rev().take(OPEN_UNREAD).copied().collect();
    let matches: HashSet<i64> = input.matches.iter().copied().collect();
    let open: HashSet<i64> = newest
        .into_iter()
        .chain(open_unread.iter().copied())
        .chain(matches.iter().copied())
        .chain(input.draft)
        .chain(messages[0].unread.then_some(first))
        .collect();
    let shown: HashSet<i64> = open
        .iter()
        .copied()
        .chain([first, messages[messages.len() - 2].id])
        .chain(unread.iter().copied())
        .chain(input.unfolded.iter().copied())
        .collect();

    let mut items = Vec::new();
    let mut run: Vec<i64> = Vec::new();
    for m in messages {
        if shown.contains(&m.id) {
            fold_or_rows(std::mem::take(&mut run), &mut items);
            items.push(Item::Message { id: m.id });
        } else {
            run.push(m.id);
        }
    }
    fold_or_rows(run, &mut items);

    Plan {
        items,
        open: messages
            .iter()
            .filter(|m| open.contains(&m.id))
            .map(|m| m.id)
            .collect(),
        unread: unread.into_iter().filter(|id| !open.contains(id)).collect(),
        rows: messages
            .iter()
            .map(|m| m.id)
            .filter(|id| input.unfolded.contains(id) && !open.contains(id))
            .collect(),
    }
}

/// A run of read Messages: a fold, or rows when it is shorter than [`MIN_RUN`].
fn fold_or_rows(run: Vec<i64>, items: &mut Vec<Item>) {
    if run.len() >= MIN_RUN {
        items.push(Item::Fold { ids: run });
    } else {
        items.extend(run.into_iter().map(|id| Item::Message { id }));
    }
}

/// The plan of this visit, after the thread changed: deleted Messages go, new mail shows (open)
/// after the Message before it. Nothing folds again, and a fold that deletes leave shorter than
/// [`MIN_RUN`] shows its Messages as rows. A Message that syncs late, older than a planned one (a
/// backfill), is not new mail: read, it joins the fold around it; unread, it splits the fold; else
/// it shows as a collapsed row. Unread mail after the last fold is new mail, whatever its date.
fn refresh(frozen: &Plan, messages: &[Message]) -> Plan {
    let here: HashSet<i64> = messages.iter().map(|m| m.id).collect();
    let position: HashMap<i64, usize> = messages
        .iter()
        .enumerate()
        .map(|(k, m)| (m.id, k))
        .collect();
    // The item that holds each planned Message.
    let mut holder: HashMap<i64, usize> = HashMap::new();
    for (i, item) in frozen.items.iter().enumerate() {
        match item {
            Item::Message { id } => {
                holder.insert(*id, i);
            }
            Item::Fold { ids } => holder.extend(ids.iter().map(|id| (*id, i))),
        }
    }
    let is_fold = |i: usize| matches!(frozen.items[i], Item::Fold { .. });
    let newest_planned = messages.iter().rposition(|m| holder.contains_key(&m.id));
    let last_folded = messages
        .iter()
        .rposition(|m| holder.get(&m.id).is_some_and(|&i| is_fold(i)))
        .or_else(|| messages.iter().position(|m| holder.contains_key(&m.id)));
    // The item of the next planned Message, for each Message.
    let mut next_known = vec![None; messages.len()];
    let mut next = None;
    for (k, m) in messages.iter().enumerate().rev() {
        if let Some(&i) = holder.get(&m.id) {
            next = Some(i);
        }
        next_known[k] = next;
    }
    // Unplanned Messages go after the item of the Message before it (or first), or into the
    // fold that holds the Messages on both sides.
    let mut after: HashMap<Option<usize>, Vec<i64>> = HashMap::new();
    let mut inside: HashMap<usize, Vec<&Message>> = HashMap::new();
    let mut new = Vec::new();
    let mut late = Vec::new();
    let mut last_known = None;
    for (k, m) in messages.iter().enumerate() {
        if let Some(&i) = holder.get(&m.id) {
            last_known = Some(i);
            continue;
        }
        if newest_planned.is_none_or(|p| k > p) || (m.unread && last_folded.is_none_or(|f| k > f)) {
            new.push(m.id);
        } else {
            late.push(m);
            if let Some(i) = last_known
                && next_known[k] == Some(i)
                && is_fold(i)
            {
                inside.entry(i).or_default().push(m);
                continue;
            }
        }
        after.entry(last_known).or_default().push(m.id);
    }
    let message = |id: &i64| Item::Message { id: *id };
    let folded: HashSet<i64> = inside
        .values()
        .flatten()
        .filter(|m| !m.unread)
        .map(|m| m.id)
        .collect();
    let mut rows: Vec<i64> = frozen
        .rows
        .iter()
        .copied()
        .filter(|id| here.contains(id))
        .chain(late.iter().map(|m| m.id).filter(|id| !folded.contains(id)))
        .collect();
    let mut items: Vec<Item> = after
        .get(&None)
        .into_iter()
        .flatten()
        .map(message)
        .collect();
    for (i, item) in frozen.items.iter().enumerate() {
        match item {
            Item::Message { id } if here.contains(id) => items.push(item.clone()),
            Item::Message { .. } => {}
            Item::Fold { ids } => {
                let mut ids: Vec<(i64, bool)> = ids
                    .iter()
                    .filter(|id| here.contains(id))
                    .map(|id| (*id, false))
                    .chain(
                        inside
                            .get(&i)
                            .into_iter()
                            .flatten()
                            .map(|m| (m.id, m.unread)),
                    )
                    .collect();
                ids.sort_by_key(|(id, _)| position[id]);
                // An unread Message never folds: it splits the fold.
                let mut run = Vec::new();
                for (id, unread) in ids {
                    if unread {
                        fold_part(std::mem::take(&mut run), &mut items, &mut rows);
                        items.push(Item::Message { id });
                    } else {
                        run.push(id);
                    }
                }
                fold_part(run, &mut items, &mut rows);
            }
        }
        items.extend(after.get(&Some(i)).into_iter().flatten().map(message));
    }
    Plan {
        items,
        open: frozen
            .open
            .iter()
            .copied()
            .filter(|id| here.contains(id))
            .chain(new)
            .collect(),
        unread: frozen
            .unread
            .iter()
            .copied()
            .filter(|id| here.contains(id))
            .chain(late.iter().filter(|m| m.unread).map(|m| m.id))
            .collect(),
        rows,
    }
}

/// What is left of a frozen fold: a fold, or rows (that download no body until opened).
fn fold_part(run: Vec<i64>, items: &mut Vec<Item>, rows: &mut Vec<i64>) {
    if run.len() < MIN_RUN {
        rows.extend(&run);
    }
    fold_or_rows(run, items);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `n` read Messages with ids 1…n; `unread` ids are unread.
    fn thread(n: i64, unread: &[i64]) -> Vec<Message> {
        (1..=n)
            .map(|id| Message {
                id,
                unread: unread.contains(&id),
            })
            .collect()
    }

    fn input(messages: Vec<Message>) -> Input {
        Input {
            messages,
            ..Input::default()
        }
    }

    /// The stack as text: "1 [2-23] 24 25", a fold as its first and last id.
    fn shape(plan: &Plan) -> String {
        plan.items
            .iter()
            .map(|item| match item {
                Item::Message { id } => id.to_string(),
                Item::Fold { ids } => format!("[{}-{}]", ids[0], ids[ids.len() - 1]),
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    #[test]
    fn a_thread_of_five_shows_every_message() {
        let plan = plan(&input(thread(5, &[])));
        assert_eq!(shape(&plan), "1 2 3 4 5");
        assert_eq!(plan.open, [5]);
    }

    #[test]
    fn a_thread_of_six_folds_its_middle() {
        // The first, the newest two; 2, 3 and 4 are a run of 3.
        let plan = plan(&input(thread(6, &[])));
        assert_eq!(shape(&plan), "1 [2-4] 5 6");
        assert_eq!(plan.open, [6], "only the newest opens");
        assert!(plan.unread.is_empty());
    }

    #[test]
    fn the_first_message_and_the_newest_two_always_show() {
        let plan = plan(&input(thread(24, &[])));
        assert_eq!(shape(&plan), "1 [2-22] 23 24");
        assert_eq!(plan.open, [24]);
    }

    #[test]
    fn unread_messages_never_fold_and_only_the_newest_three_open() {
        // The board "unread": 5 unread at the end.
        let plan = plan(&input(thread(24, &[20, 21, 22, 23, 24])));
        assert_eq!(shape(&plan), "1 [2-19] 20 21 22 23 24");
        assert_eq!(plan.open, [22, 23, 24]);
        assert_eq!(plan.unread, [20, 21], "older unread are rows with the dot");
    }

    #[test]
    fn an_unread_first_message_opens() {
        let plan = plan(&input(thread(10, &[1])));
        assert_eq!(shape(&plan), "1 [2-8] 9 10");
        assert_eq!(plan.open, [1, 10]);
        assert!(plan.unread.is_empty());
    }

    #[test]
    fn an_unread_message_in_the_middle_splits_the_fold() {
        let plan = plan(&input(thread(20, &[10])));
        assert_eq!(shape(&plan), "1 [2-9] 10 [11-18] 19 20");
        assert_eq!(plan.open, [10, 20]);
    }

    #[test]
    fn runs_of_one_or_two_show_as_rows() {
        // Unread 4 and 8 leave runs 2-3 (two), 5-7 (three) and 9 (one before the newest two).
        let plan = plan(&input(thread(11, &[4, 8])));
        assert_eq!(shape(&plan), "1 2 3 4 [5-7] 8 9 10 11");
        let plan = super::plan(&input(thread(7, &[3])));
        assert_eq!(shape(&plan), "1 2 3 4 5 6 7", "runs of 1 and 2");
    }

    #[test]
    fn search_matches_show_open_and_split_the_fold() {
        // The board "search": message 14 matches "catering".
        let plan = plan(&Input {
            matches: vec![14],
            ..input(thread(24, &[]))
        });
        assert_eq!(shape(&plan), "1 [2-13] 14 [15-22] 23 24");
        assert_eq!(plan.open, [14, 24]);
    }

    #[test]
    fn a_draft_reply_shows_its_message_open_and_splits_the_fold() {
        let plan = plan(&Input {
            draft: Some(14),
            ..input(thread(24, &[]))
        });
        assert_eq!(shape(&plan), "1 [2-13] 14 [15-22] 23 24");
        assert_eq!(plan.open, [14, 24]);
    }

    #[test]
    fn messages_unfolded_on_an_earlier_visit_stay_rows() {
        // You showed the 10 newest of 2-22 last time: 13-22 stay; 2-12 fold again.
        let plan = plan(&Input {
            unfolded: (13..=22).collect(),
            ..input(thread(24, &[]))
        });
        assert_eq!(shape(&plan), "1 [2-12] 13 14 15 16 17 18 19 20 21 22 23 24");
        assert_eq!(plan.open, [24], "unfolded rows are collapsed");
        assert_eq!(
            plan.rows,
            (13..=22).collect::<Vec<_>>(),
            "and still wait to be opened before their bodies download"
        );
    }

    #[test]
    fn the_plan_is_frozen_while_the_thread_is_open() {
        let opened = plan(&input(thread(24, &[20, 21, 22, 23, 24])));
        // The thread is marked read after 0.6 s: the rule does not run again, the dots stay.
        let later = plan(&Input {
            frozen: Some(opened.clone()),
            ..input(thread(24, &[]))
        });
        assert_eq!(later, opened);
    }

    #[test]
    fn new_mail_adds_an_open_card_at_the_end_and_folds_nothing() {
        let opened = plan(&input(thread(24, &[])));
        let later = plan(&Input {
            frozen: Some(opened),
            ..input(thread(26, &[25, 26]))
        });
        // 23 stays a row although it is now the fourth newest.
        assert_eq!(shape(&later), "1 [2-22] 23 24 25 26");
        assert_eq!(later.open, [24, 25, 26], "the card you read stays open");
    }

    #[test]
    fn new_mail_while_you_read_the_newest_card_keeps_it_open() {
        let opened = plan(&input(thread(6, &[6])));
        assert_eq!(opened.open, [6]);
        let later = plan(&Input {
            frozen: Some(opened),
            ..input(thread(7, &[7]))
        });
        assert_eq!(shape(&later), "1 [2-4] 5 6 7");
        assert_eq!(later.open, [6, 7]);
    }

    #[test]
    fn a_short_thread_that_grows_while_open_does_not_fold() {
        let opened = plan(&input(thread(5, &[])));
        let later = plan(&Input {
            frozen: Some(opened),
            ..input(thread(8, &[]))
        });
        assert_eq!(shape(&later), "1 2 3 4 5 6 7 8");
    }

    #[test]
    fn deleted_messages_leave_the_plan() {
        let opened = plan(&input(thread(24, &[])));
        let mut messages = thread(24, &[]);
        messages.retain(|m| m.id != 5 && m.id != 23);
        let later = plan(&Input {
            frozen: Some(opened),
            ..input(messages)
        });
        assert_eq!(shape(&later), "1 [2-22] 24");
        let Item::Fold { ids } = &later.items[1] else {
            panic!("a fold")
        };
        assert_eq!(ids.len(), 20);
    }

    #[test]
    fn a_fold_that_deletes_leave_shorter_than_three_shows_its_rows() {
        let opened = plan(&input(thread(10, &[])));
        assert_eq!(shape(&opened), "1 [2-8] 9 10");
        let mut messages = thread(10, &[]);
        messages.retain(|m| !(3..=7).contains(&m.id));
        let later = plan(&Input {
            frozen: Some(opened),
            ..input(messages)
        });
        assert_eq!(shape(&later), "1 2 8 9 10");
        assert_eq!(later.open, [10]);
        assert_eq!(later.rows, [2, 8], "rows from a fold: no body until opened");
    }

    #[test]
    fn mail_that_arrives_late_shows_after_the_message_before_it() {
        // Message 30 sorts between 1 and 2 (an older message that synced late).
        let opened = plan(&input(thread(10, &[])));
        let mut messages = thread(10, &[]);
        messages.insert(
            1,
            Message {
                id: 30,
                unread: false,
            },
        );
        let later = plan(&Input {
            frozen: Some(opened),
            ..input(messages)
        });
        assert_eq!(shape(&later), "1 30 [2-8] 9 10");
        assert_eq!(
            later.open,
            [10],
            "older mail is not new mail: it does not open"
        );
        assert_eq!(later.rows, [30], "a row: no body until opened");
    }

    #[test]
    fn a_backfill_of_older_mail_opens_nothing() {
        // The thread opened with 31…60; a sync then brings 40 older read messages (1…30 are older
        // than all of them here, ids 101…140 sort first).
        let opened = plan(&input(
            (31..=60).map(|id| Message { id, unread: false }).collect(),
        ));
        assert_eq!(shape(&opened), "31 [32-58] 59 60");
        let messages: Vec<Message> = (101..=140)
            .chain(31..=60)
            .map(|id| Message {
                id,
                unread: id == 140,
            })
            .collect();
        let later = plan(&Input {
            frozen: Some(opened),
            ..input(messages)
        });
        assert_eq!(later.open, [60], "only the newest is open");
        assert_eq!(later.rows.len(), 40);
        assert_eq!(later.unread, [140], "a late unread message keeps its dot");
        assert_eq!(later.items.len(), 44);
    }

    #[test]
    fn a_late_message_inside_a_fold_joins_the_fold_in_thread_order() {
        let opened = plan(&input(thread(30, &[])));
        assert_eq!(shape(&opened), "1 [2-28] 29 30");
        // Message 50 sorts between 9 and 10.
        let mut messages = thread(30, &[]);
        messages.insert(
            9,
            Message {
                id: 50,
                unread: false,
            },
        );
        let later = plan(&Input {
            frozen: Some(opened),
            ..input(messages)
        });
        assert_eq!(shape(&later), "1 [2-28] 29 30");
        let Item::Fold { ids } = &later.items[1] else {
            panic!("a fold")
        };
        assert_eq!(ids.len(), 28);
        assert_eq!(&ids[7..10], [9, 50, 10]);
        assert_eq!(later.open, [30]);
        assert!(later.rows.is_empty());
    }

    #[test]
    fn a_late_unread_message_inside_a_fold_splits_it() {
        let opened = plan(&input(thread(30, &[])));
        let mut messages = thread(30, &[]);
        messages.insert(
            9,
            Message {
                id: 50,
                unread: true,
            },
        );
        let later = plan(&Input {
            frozen: Some(opened),
            ..input(messages)
        });
        assert_eq!(
            shape(&later),
            "1 [2-9] 50 [10-28] 29 30",
            "unread never folds"
        );
        assert_eq!(later.open, [30]);
        assert_eq!(later.rows, [50]);
        assert_eq!(later.unread, [50], "a row with the dot");
    }

    #[test]
    fn unread_mail_after_the_last_fold_is_new_mail_whatever_its_date() {
        // Message 60 is dated between 29 and 30 (a clock skew): it arrived, so it opens.
        let opened = plan(&input(thread(30, &[])));
        let mut messages = thread(30, &[]);
        messages.insert(
            29,
            Message {
                id: 60,
                unread: true,
            },
        );
        let later = plan(&Input {
            frozen: Some(opened),
            ..input(messages)
        });
        assert_eq!(shape(&later), "1 [2-28] 29 60 30");
        assert_eq!(later.open, [30, 60]);
        assert!(later.rows.is_empty());
    }

    #[test]
    fn the_bridge_reads_and_writes_json() {
        let json = r#"{"messages":[{"id":1,"unread":false},{"id":2,"unread":false},{"id":3,"unread":false},{"id":4,"unread":false},{"id":5,"unread":false},{"id":6,"unread":true}]}"#;
        let input: Input = serde_json::from_str(json).unwrap();
        let out = plan_json(json);
        assert_eq!(
            out,
            r#"{"items":[{"kind":"message","id":1},{"kind":"fold","ids":[2,3,4]},{"kind":"message","id":5},{"kind":"message","id":6}],"open":[6],"unread":[],"rows":[]}"#
        );
        let frozen: Plan = serde_json::from_str(&out).unwrap();
        assert_eq!(frozen, plan(&input));
    }

    #[test]
    fn bad_input_never_panics() {
        for json in [
            "",
            "{",
            "7",
            r#"{"messages":[{"id":"x"}]}"#,
            r#"{"messages":null}"#,
        ] {
            assert_eq!(plan_json(json), "", "{json}");
        }
        // An empty thread and a frozen plan with unknown ids are fine.
        assert_eq!(plan(&Input::default()), Plan::default());
        let ghost = Plan {
            items: vec![Item::Fold { ids: vec![99] }],
            open: vec![99],
            unread: vec![99],
            rows: vec![99],
        };
        let later = plan(&Input {
            frozen: Some(ghost),
            ..input(thread(2, &[]))
        });
        assert_eq!(shape(&later), "1 2");
        assert_eq!(later.open, [1, 2]);
    }
}
