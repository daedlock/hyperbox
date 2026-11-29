//! Who sends meeting invitations and answers (RFC 6638), as Thunderbird's `checkServerCaps`
//! and `checkPrincipalsNameSpace` read it: the server does it when the home's `DAV` header
//! has `calendar-auto-schedule` and the principal has a `schedule-outbox-URL`. Otherwise the
//! engine sends them by mail (iMIP).

use hyperbox_core::contract::calendar::Scheduling;
use hyperbox_core::contract::{Error, Result};
use reqwest::StatusCode;
use reqwest::header::HeaderMap;

use crate::CalDav;
use crate::dav::{self, Ask, Depth};
use crate::xml::Ns;

impl CalDav {
    /// [`CalDav::scheduling`], asked at each calendar list and before each write until it is
    /// known: then the engine knows after the first list who sends its messages. A network
    /// fault or a sign-in is the write's error (a list keeps its own answer). Any other failure leaves it unknown (`None`): the write goes on, nothing
    /// is kept, and the next write asks again.
    pub(crate) async fn schedules(&self) -> Result<Option<Scheduling>> {
        if let Some(known) = self.scheduling.get() {
            return Ok(Some(*known));
        }
        match self.scheduling().await {
            Ok(found) => Ok(Some(*self.scheduling.get_or_init(|| found))),
            Err(error) if transient(&error) => Err(error),
            Err(_) => Ok(None),
        }
    }

    /// Who sends the messages, as the last question found it. `None` (nobody: the engine sends
    /// no mail) until it is known, so guests never get a mail while the server may send one.
    pub(crate) fn known_scheduling(&self) -> Scheduling {
        self.scheduling.get().copied().unwrap_or(Scheduling::None)
    }

    /// Asks the home and the person's principal. An `OPTIONS` without the feature costs one
    /// request. After `OPTIONS` names `calendar-auto-schedule`, only a principal that answers
    /// without a `schedule-outbox-URL` makes it `Imip`: a principal that cannot be read (a
    /// refusal, a redirect, another host, a bad answer) is `Server`, because a missing mail is better than
    /// a second invitation to people outside the account.
    pub async fn scheduling(&self) -> Result<Scheduling> {
        let answer = self
            .dav
            .send(dav::method("OPTIONS"), &self.home, None, None, Ask::SMALL)
            .await?;
        // A server that does not know OPTIONS has no scheduling either.
        if matches!(
            answer.status,
            StatusCode::METHOD_NOT_ALLOWED | StatusCode::NOT_IMPLEMENTED
        ) {
            return Ok(Scheduling::Imip);
        }
        if !answer.is_success() {
            return Err(dav::failure(&answer));
        }
        if !auto_schedule(&answer.headers) {
            return Ok(Scheduling::Imip);
        }
        match self.outbox().await {
            Ok(true) => Ok(Scheduling::Server),
            Ok(false) => Ok(Scheduling::Imip),
            Err(error @ (Error::Offline(_) | Error::Auth(_) | Error::Blocked { .. })) => Err(error),
            Err(_) => Ok(Scheduling::Server),
        }
    }

    /// The person's principal has a `schedule-outbox-URL`.
    async fn outbox(&self) -> Result<bool> {
        let answer = self
            .dav
            .propfind(
                &self.home,
                Depth::Zero,
                "<d:current-user-principal/>",
                Ask::SMALL,
            )
            .await?;
        let Some(principal) = dav::responses(&dav::multistatus(&answer)?)
            .find_map(|r| dav::prop_href(r, Ns::Dav, "current-user-principal"))
            .map(|href| dav::same_origin(&self.home, href))
            .transpose()?
        else {
            return Ok(false);
        };
        let answer = self
            .dav
            .propfind(
                &principal,
                Depth::Zero,
                "<c:schedule-outbox-URL/>",
                Ask::SMALL,
            )
            .await?;
        Ok(dav::responses(&dav::multistatus(&answer)?)
            .any(|r| dav::prop_href(r, Ns::CalDav, "schedule-outbox-URL").is_some()))
    }
}

/// A fault that the write itself waits out: the question is asked again with it.
fn transient(error: &Error) -> bool {
    matches!(
        error,
        Error::Offline(_) | Error::Server { .. } | Error::Auth(_) | Error::Blocked { .. }
    )
}

/// The `DAV` header names `calendar-auto-schedule` (it can come in several header lines).
fn auto_schedule(headers: &HeaderMap) -> bool {
    headers
        .get_all("DAV")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .any(|token| token.trim().eq_ignore_ascii_case("calendar-auto-schedule"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::header::HeaderValue;

    #[test]
    fn the_feature_is_one_token_of_any_dav_line() {
        let mut headers = HeaderMap::new();
        headers.append("DAV", HeaderValue::from_static("1, 2, 3, calendar-access"));
        assert!(!auto_schedule(&headers));
        headers.append(
            "DAV",
            HeaderValue::from_static("calendar-schedule, Calendar-Auto-Schedule"),
        );
        assert!(auto_schedule(&headers));
        let mut near = HeaderMap::new();
        near.append(
            "DAV",
            HeaderValue::from_static("calendar-auto-schedule-x, no-calendar-auto-schedule"),
        );
        assert!(!auto_schedule(&near));
    }
}
