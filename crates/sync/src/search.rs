//! Server search membership is durable. Headers and bodies remain in the mail store.
use hyperbox_core::contract::Result;
use hyperbox_core::contract::model::{AccountId, ThreadId};
use hyperbox_core::contract::query::{Query, Term};
use hyperbox_core::contract::store::CachedSearch;

use crate::Engine;
use crate::clock::Clock;

/// The saved server response as local threads. A stale result can still be shown offline.
#[derive(Debug, PartialEq, Eq)]
pub struct CachedMatches {
    pub threads: Vec<ThreadId>,
    pub limit: usize,
    pub more: bool,
    pub fresh: bool,
}

const FRESH_SECONDS: i64 = 5 * 60;

pub(crate) fn fresh(page: &CachedSearch, clock: &Clock) -> bool {
    (0..FRESH_SECONDS).contains(&(clock.now_ms() / 1000).saturating_sub(page.fetched_at))
}

fn provider_query(account: AccountId, query: &Query) -> Option<Query> {
    let mut provider_query = Query::default();
    for clause in &query.clauses {
        if let Term::Account(wanted) = clause.term {
            if (wanted == account) == clause.negated {
                return None;
            }
            continue;
        }
        let mut clause = clause.clone();
        if let Term::TextPrefix(word) = clause.term {
            clause.term = Term::Text(word);
        }
        provider_query.clauses.push(clause);
    }
    (!provider_query.clauses.is_empty()).then_some(provider_query)
}

impl Engine {
    /// Read the previous server matches even when the account is offline. Reports the
    /// saved request limit, whether there are further hits, and whether the result is fresh.
    pub async fn cached_search(
        &self,
        account: AccountId,
        query: &Query,
    ) -> Result<Option<CachedMatches>> {
        let Some(query) = provider_query(account, query) else {
            return Ok(None);
        };
        let clock = self.inner.clock.clone();
        self.read(move |store| {
            let Some(page) = store.cached_search(account, &query)? else {
                return Ok(None);
            };
            let ids = store.threads_for_remote(account, &page.remote_ids)?;
            Ok(Some(CachedMatches {
                threads: ids,
                limit: page.limit,
                more: page.more,
                fresh: fresh(&page, &clock),
            }))
        })
        .await
    }

    /// Return up to `limit` server matches as local threads, fetching missing headers
    /// when the saved result is stale or does not cover the requested page.
    pub async fn search_remote(
        &self,
        account: AccountId,
        query: &Query,
        limit: usize,
    ) -> Result<(Vec<ThreadId>, bool)> {
        let Some(query) = provider_query(account, query) else {
            return Ok((Vec::new(), false));
        };
        if limit == 0 {
            return Ok((Vec::new(), false));
        }
        let worker = self
            .loops()
            .running
            .get(&account)
            .map(|r| r.worker.clone())
            .ok_or_else(|| {
                hyperbox_core::contract::Error::Offline("This account is not connected.".into())
            })?;
        worker.search_page(&query, limit.min(200)).await
    }
}
