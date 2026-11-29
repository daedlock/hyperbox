# Microsoft (Outlook.com and Microsoft 365) for Hyperbox: current facts as of Nov 2026

I made no changes to the repo. Everything below comes from the web; nothing comes from the code.

## 1. Entra app registration (public desktop client)

- **Registration.** Register one app with audience "any Entra directory + personal Microsoft accounts" (`signInAudience=AzureADandPersonalMicrosoftAccount`), on the platform "Mobile and desktop applications". Use the `/common` authority and auth code + PKCE. There is no client secret.
- **Redirect URI.** Loopback is allowed: `http://localhost` and `http://localhost/path` are valid, and the port is ignored when Entra matches a localhost URI. Microsoft prefers `127.0.0.1`, but the portal does not accept `http://127.0.0.1`; you must add it in the manifest under `replyUrlsWithType`. IPv6 `[::1]` is not supported. Apps that accept personal accounts cannot have query parameters in the redirect URI. Register only one localhost URI per path. https://learn.microsoft.com/en-us/entra/identity-platform/reply-url
- **Refresh tokens.** They last 90 days, and each use returns a new one; keep the new one and delete the old one. A refresh token is bound to the user and client, not to one resource. It can be revoked at any time (password reset by an admin, user revocation), so map that failure to `Auth` and ask the user to sign in again. https://learn.microsoft.com/en-us/entra/identity-platform/refresh-tokens
- **Admin consent is the biggest risk.** Since Oct–Nov 2025, the Microsoft-managed default user consent policy blocks user consent for these scopes:
  - Graph: `Mail.*`, `Calendars.*`, `MailboxFolder.*`, `MailboxSettings.*`, `Contacts.ReadWrite`, `Tasks.*`, `People.Read`
  - Exchange: `IMAP.AccessAsUser.All`, `POP.AccessAsUser.All`, `EWS.AccessAsUser.All`, `EAS.AccessAsUser.All`

  `SMTP.Send` is not on the list. The only exception is the built-in policy `microsoft-user-default-allow-consent-apps`, which covers Apple Mail, Spark, eM Client, Samsung and Android Mail, and Thunderbird (`9e5f94bc-…`). Microsoft documents no process for getting an app onto that list.

  The effect: a new Hyperbox client ID will hit "Need admin approval" in most work tenants for **both** IMAP and Graph. Personal Outlook.com accounts are not affected. Plan the UX for it: an admin-consent URL `https://login.microsoftonline.com/{tenant}/adminconsent?client_id=…`, a clear error state, and a "send this link to your IT admin" flow. Publisher verification (an MPN ID) is a prerequisite for credibility. Sources: https://learn.microsoft.com/en-us/entra/identity/enterprise-apps/manage-app-consent-policies, https://blog.admindroid.com/microsoft-requires-admin-consent-for-apps-accessing-exchange-teams-apis/, https://mc.merill.net/message/MC1304287

## 2. IMAP/SMTP with OAuth

- **Scopes:** `https://outlook.office.com/IMAP.AccessAsUser.All`, `https://outlook.office.com/SMTP.Send`, plus `offline_access`. The same scopes work for Microsoft 365 and Outlook.com.
- **SASL XOAUTH2:** `base64("user=" + email + "\x01auth=Bearer " + token + "\x01\x01")`, sent as `AUTHENTICATE XOAUTH2 <b64>` on IMAP and `AUTH XOAUTH2` on SMTP. On failure the server replies `NO AUTHENTICATE failed` (IMAP) or `535 5.7.3` (SMTP). For a shared mailbox, put the shared address in `user=`. https://learn.microsoft.com/en-us/exchange/client-developer/legacy-protocols/how-to-authenticate-an-imap-pop-smtp-application-by-using-oauth
- **Hosts:**
  - IMAP: `outlook.office365.com:993` (TLS) for both account types.
  - SMTP for Outlook.com: `smtp-mail.outlook.com:587` with STARTTLS.
  - SMTP for Microsoft 365: `smtp.office365.com:587` with STARTTLS.

  https://support.microsoft.com/office/pop-imap-and-smtp-settings-8361e398-8af4-4e97-b147-6c6c4ac95353
- **Basic auth:**
  - Outlook.com: off since 16 Sep 2024; app passwords no longer work for mail. IMAP is **off by default**, and the user must switch on Settings > Mail > Forwarding and IMAP. That needs its own onboarding error state.
  - Exchange Online: basic auth is gone except for SMTP AUTH. Basic SMTP AUTH ends by default at the end of Dec 2026, and the final removal date will be announced in H2 2027 (https://mc.merill.net/message/MC786329). It is irrelevant to us: use OAuth only.
- **SMTP AUTH can be off even with OAuth.** Microsoft recommends tenants disable it. It is off when "security defaults" is on, and admins can control it per tenant (`Set-TransportConfig -SmtpClientAuthenticationDisabled`) or per mailbox (`Set-CASMailbox`). Many M365 users will therefore have IMAP but **no SMTP**. Graph `sendMail` is the fallback. https://learn.microsoft.com/en-us/Exchange/clients-and-mobile-in-exchange-online/authenticated-client-smtp-submission
- **Limits.** About 20 concurrent IMAP connections per mailbox; Microsoft Q&A answers say 8–20, and Microsoft publishes no current official page. IMAP migration notes also cite about 150 MB per 5 min. Use at most 2–4 connections and IDLE on INBOX only. https://learn.microsoft.com/en-us/answers/questions/1631696/imap-application-needs-more-than-8-client-connecti

## 3. One refresh token, two resources

You cannot get one access token for `outlook.office.com` and `graph.microsoft.com` together. If you ask for both, the token covers only the first resource. Sign in once with all scopes (consent) plus `offline_access`, then use the **same refresh token** in two token requests: one with `https://outlook.office.com/IMAP.AccessAsUser.All https://outlook.office.com/SMTP.Send`, and one with `https://graph.microsoft.com/Calendars.ReadWrite …`. Cache two access tokens per account and refresh each on its own; they have different `exp`. https://learn.microsoft.com/en-us/entra/msal/javascript/browser/resources-and-scopes, https://learn.microsoft.com/en-us/entra/identity-platform/refresh-tokens

## 4. Graph calendar

- **Scope:** `Calendars.ReadWrite`. It works for work and personal accounts but needs admin consent in default tenants (see 1).
- **Delta:**
  - Calls: `GET /me/calendarView/delta?startDateTime=…&endDateTime=…`. The v1.0 doc says "primary calendar". Use `/me/calendars/{id}/calendarView/delta` for the other calendars, but test it first.
  - No `$select`, `$filter`, `$expand`, `$orderby` or `$search`.
  - The window is fixed by the first call; to move the window, start a new delta round.
  - Page size: `Prefer: odata.maxpagesize`. Time zone: `Prefer: outlook.timezone`; without it, results are in UTC.
  - `@removed` (reason `deleted`) also reports events *outside* the window. Filter them; do not delete local data blindly.
  - Delta returns expanded instances (occurrences and exceptions), not series masters.

  https://learn.microsoft.com/en-us/graph/api/event-delta?view=graph-rest-1.0
- **Token expiry:** Outlook delta tokens have **no fixed lifetime**; the server drops them from a cache. You get a `syncStateNotFound` 4xx, or a `410 Gone` with a `Location` header that means "resync". Both map to the contract's `CursorExpired` (full sync). Replays happen, so merges must be idempotent. https://learn.microsoft.com/en-us/graph/delta-query-overview
- **Recurrence:**
  - `type` is `singleInstance`, `occurrence`, `exception` or `seriesMaster`. Instances link to their master through `seriesMasterId`, and the pattern is `recurrence: patternedRecurrence` (a JSON pattern plus a range, not RRULE).
  - `cancelledOccurrences` and `exceptionOccurrences` are returned only on a GET of the series master.
  - `iCalUId` differs per occurrence.
  - `transactionId` makes a POST idempotent (needed for outbox retries).
  - Ids change on a move unless you send `Prefer: IdType="ImmutableId"`. Always send it.

  https://learn.microsoft.com/en-us/graph/api/resources/event?view=graph-rest-1.0
- **Online meetings:** set `isOnlineMeeting=true` and `onlineMeetingProvider` (`teamsForBusiness`, `skypeForBusiness` or `skypeForConsumer`). After that the meeting cannot be changed back. The join URL is in `onlineMeeting.joinUrl`. I believe `teamsForBusiness` is not available for personal accounts and that Skype consumer is retired, but I did not confirm this; check `calendar.allowedOnlineMeetingProviders`.
- **Invitations:** Graph has no `sendUpdates` flag. A POST or PATCH on an event with attendees always sends invitations and updates. Use `event/cancel` (organizer, with a comment) and `accept`, `tentativelyAccept` and `decline` with `sendResponse`. There can be at most 500 attendees.
- **Throttling:** 10,000 requests per 10 min per app per mailbox, and 4 concurrent requests per app per mailbox. On a 429, respect `Retry-After`. Reuse `crates/gmail/src/quota.rs` as the model for a per-mailbox limiter. Sources: https://devblogs.microsoft.com/microsoft365dev/throttling-for-outlook-api-and-microsoft-graph/ (older post) and https://github.com/microsoftgraph/microsoft-graph-docs-contrib/blob/main/concepts/throttling-limits.md (doc source; the rendered page did not show Outlook limits when I fetched it).

## 5. Push notifications and the end of EWS

- **Graph change notifications** come only through webhooks (a public HTTPS `notificationUrl`), Event Hubs or Event Grid. A desktop client cannot use them without a relay server. Outlook subscriptions last at most 10,080 min (about 7 days), or 1 day with resource data, with at most 1,000 per mailbox. **For a desktop app: poll delta** (for example every 1–5 min while the app is in the foreground), plus IMAP IDLE for mail. https://learn.microsoft.com/en-us/graph/change-notifications-overview
- **EWS:** off by default in Exchange Online from **1 Oct 2026** (admins can keep it on with an AppID allow-list) and **permanently off on 1 Apr 2027**, with no exceptions. Do not build on EWS. https://techcommunity.microsoft.com/blog/exchange/exchange-online-ews-your-time-is-almost-up/4492361

## 6. Graph mail instead of IMAP

- **API:** delta is per folder, `GET /me/mailFolders/{id}/messages/delta`, with `$select`, `$top` and `$expand` supported. The only filter is `receivedDateTime ge|gt`, and the only order is `receivedDateTime desc`. `changeType=created|updated|deleted` is available. Moves show up as `@removed` in the old folder, and read-state changes also appear. There is also `mailFolders/delta`. Full RFC 822 source comes from `/messages/{id}/$value`. https://learn.microsoft.com/en-us/graph/api/message-delta?view=graph-rest-1.0
- **Pros:**
  - One protocol and one token for mail and calendar.
  - It works when the tenant blocks IMAP or SMTP AUTH (`sendMail`).
  - Server-side categories and focused flags.
  - Immutable ids, and HTTP only.
- **Cons:**
  - Same admin-consent wall as IMAP.
  - Throttled to 4 concurrent requests per mailbox.
  - One delta stream per folder.
  - No push without a server.
  - A second mail engine to build next to the generic IMAP one.
  - Search is not IMAP SEARCH.
- **Recommendation for slicing:**
  - Microsoft mail over IMAP+XOAUTH2 first, because it reuses the generic IMAP engine that Fastmail, iCloud and Yahoo need anyway.
  - Graph for calendar.
  - Graph `sendMail` as the fallback when SMTP AUTH is off.
  - Graph mail as a later backend.

## 7. What other clients do

- **Thunderbird**
  - Uses IMAP/SMTP with OAuth by default. It is on Microsoft's mail-client consent allow-list, so users in default tenants can consent themselves.
  - Microsoft "changed the way they classify certain clients", and Thunderbird's old setup no longer counted as a desktop client.
  - Before version 153 the Microsoft sign-in opened in a tab inside Thunderbird; from 153 it opens in the system browser.
  - Graph support is new and covers **mail only**; calendar is not yet supported. Its scopes: `User.Read`, `MailboxFolder.ReadWrite`, `Mail.ReadWrite`, `Mail.Send`, `offline_access`.

  https://support.mozilla.org/en-US/kb/microsoft-oauth-authentication-and-thunderbird-202 (the page did not load when I fetched it; I took these facts from the search results), https://wiki.mozilla.org/Thunderbird:Microsoft_Graph_API
- **Evolution and GNOME**
  - evolution-ews 3.60 ships a "Microsoft 365" (Graph) account type for mail, calendar and contacts, next to EWS.
  - Graph gaps: no Global Address List, and shared calendars must be added in OWA first.
  - Server notifications do not work, because Graph push needs a webhook server.
  - GOA has a Microsoft 365 provider, but the maintainer says to set up the account directly in Evolution instead.
  - Users of free (personal) accounts do not need to configure an app or tenant ID.

  https://discourse.gnome.org/t/is-microsoft-365-graph-api-expected-to-be-available-in-evolution-3-60-x/36019, https://discourse.gnome.org/t/evolution-w-microsoft365-account-type-doesnt-appear-to-work-with-server-notifications/26592

## Not confirmed

- Whether `/me/calendars/{id}/calendarView/delta` works on v1.0 for every calendar.
- Which online-meeting providers personal accounts can use.
- A current official page for the IMAP connection limit.

Test each of these with a fake server and a throwaway test tenant before you write a contract.