# Journey spec: search (local and server)

Task: HB-053. Status: review, 2026-11-11. Owner: PM. Next: Designer (HB-054), engine (HB-055), build (HB-045 part 2, after the MVP).
Words follow `CONTEXT.md`. UI copy is in quotes; glossary words in UI copy are lowercase, except proper names (Unified Inbox, Outbox, Folder names, Account names).

## 1. Who and why

**Who.** A person with 1–4 Accounts and years of mail. Some old mail is only on the server: the first sync is not finished, or a later sync window keeps only recent mail on this computer.

**Why they search.** In order of frequency:
1. "Find the Message from this person about this thing" (`from:` plus one or two words).
2. "Find the file someone sent me" (`has:attachment` plus a word).
3. "Find the receipt, the ticket, the code" (one rare word: an order number, a booking code).
4. "Is there anything about X at all?" (one word, all Accounts).

**What they need.** Results while they type. Recent results first. The match visible in the row. No jumping list. A clear answer when nothing matches. A clear answer when the server could not be asked.

## 2. Rules

1. **Local first, server second.** Hyperbox searches this computer at once, as you type. It asks the server of each Account in scope after you stop typing (section 4). Server results never replace or move local results.
2. **Two groups, one list.** Group 1: results on this computer. Group 2: results that only the server found, under a group header. Rows from the server go only into group 2, at the end. A row that is in group 1 never shows again in group 2.
3. **Order.** Always newest first, in each group (owner, 2026-11-12: no Sort option). The footer does not say the order, and the result count is in the list header ("%n results"), not the footer.
4. **Scope.** Search starts where you are:
   - From the Unified Inbox, Starred, Sent, Drafts or Archive: all Folders of all Accounts.
   - From a Folder (FolderPanel): that Folder only. The field starts with a scope chip ("Legal" with the Account dot). Backspace on the empty field removes the chip, and the search covers everything.
   - From one Account's Inbox: that Account only (scope chip "Gmail" with its dot).
5. **Trash and Spam are left out** unless the query has an `in:` term (HB-045 rule). Section 5, state 15, shows how people still find mail there.
6. **Word starts match.** The last word you type matches the start of words: "fl" finds "flight", not "inflight". Earlier words match whole words. Operators follow `contract::query` (`from:`, `to:`, `subject:`, `in:`, `is:unread`, `is:starred`, `is:automated`, `has:attachment`, `after:`, `before:`, `-`, quotes).
7. **No surprise reads.** A result shows in the reader only when you select it. Typing never opens a thread, so typing never marks mail as read.
8. **Going back is exact.** When search ends, the list, the scroll position, the selected thread and the reader come back as they were.

## 3. Steps: from "/" to an opened result

1. Press `/` (or click the field). Focus goes to the field. If a query is there, its text is selected. The list does not change yet.
2. Type. After a 150 ms pause, the list shows local results (group 1). The title changes from the place name to "Search". The reader goes blank (no toolbar), as on the SearchEmpty artboard.
3. Finish an operator with a space (`from:lina `). It becomes a chip. A quoted value becomes a chip when the closing quote is typed.
4. Stop typing for 1 s, or press Enter. Server search starts for each Account in scope that is online (state 5).
5. Press Down or Tab, or click a row. The first (or clicked) row is selected and opens in the reader. In the reader, the Messages that match are open, the others collapsed, and the first match is scrolled into view with its words highlighted.
6. Use J/K or Up/Down to move in the results. The reader follows. Enter moves focus into the reader; Esc returns to the list.
7. Act on a result (Archive, Star, Delete …) as in any list (`actions.md`). The row leaves the results only if it no longer matches the query.
8. Leave search: Esc in the field (state 17), the clear button, or a rail item.

## 4. When the server is asked

- After the user stops typing for 1 s, or at once on Enter.
- Only for a query that parses and has at least 2 characters of free text or one complete operator.
- Only for Accounts in scope that are online and signed in.
- A new query cancels the server searches of the old one.
- If a query has a part that a server cannot do (for example `is:automated`), that Account is not asked; the footer says why (state 11d).
- Owner question Q1: always ask the server automatically, or only on Enter and the "Search the server" action.

## 5. States

Each state: trigger, then what the **field**, the **list**, the **footer** and the **reader** show. Copy is exact. `<Account>` is the Account display name ("Gmail", "Work"). Counts use thin rules: "1 result", "%n results", "1,000+ results".

### 1. Not searching
- Trigger: the normal list.
- Field: placeholder "Search mail"; in a Folder: "Search Legal"; in one Account: "Search Gmail".
- List, footer, reader: the place as usual.

### 2. Field focused, empty
- Trigger: `/`, a click, or the clear button.
- Field: focus ring, placeholder, scope chip if any.
- List: unchanged (the place you came from).
- Footer, reader: unchanged.
- Owner question Q2: show recent searches here (a small list under the field)? Default: no.

### 3. Typing
- Trigger: any character, 150 ms pause.
- Field: text; finished operators as chips (Geist Mono); a not-finished operator (`after:`, `from:` with no value) stays as plain text and is not checked yet.
- List: title "Search"; meta "%n results"; local rows with the matched words on `highlight` in sender, subject and snippet. The snippet is the passage with the first match, not the start of the body. No row is selected.
- Footer: start "Searched this computer"; no end text.
- Reader: blank.
- Rule: no "No mail matches" while the user types. If local results are 0 during typing, the list keeps the previous results (dimmed to `fg-subtle`) until the 150 ms pause ends with 0 results; then state 8 or 9.

### 4. Local results
- Trigger: the local query returned rows.
- Field: as state 3.
- List: group 1 only. Meta "%n results" (the real total, not the loaded rows).
- Footer: start "Searched this computer" (before or without server search).
- Reader: blank until a row is selected; then the result (step 5).

### 5. Searching the server
- Trigger: section 4.
- List: unchanged. No spinner in the list.
- Footer start: spinner (after `delay-spinner`) and "Searching Gmail…"; two Accounts: "Searching Gmail and Work…"; three or more: "Searching %n accounts…".
- Reader: unchanged.

### 6. Server results arrive
- Trigger: one Account's server search returns.
- List: group 2 under the header "On the server" with its count ("On the server · 4"). Rows in group 2 show the Account dot and, for Threads not on this computer, a `globe` icon (tooltip "Not downloaded yet"). Rows are added only at the end of group 2. Selection, focus and scroll position stay. If group 2 is below the visible area, the footer start adds "· 4 more on the server", and a click scrolls to the header.
- Meta: total of both groups.
- Footer start, when all Accounts answered: "Searched this computer and Gmail" (one Account), "Searched this computer and 3 accounts" (three or more). While one is still running: "Searched this computer and Gmail · Searching Work…".

### 7. Counts
- Meta: "%n results" = group 1 + group 2. Over 999: "1,000+ results".
- Group header: "On the server · %n".
- Group 1 has no header when group 2 is empty. When group 2 exists, group 1 gets the header "On this computer · %n".

### 8. No local results, server search running or to come
- Trigger: local query returned 0, and section 4 allows a server search.
- List: empty state, icon `search`, title "Searching Gmail…" (or "Searching %n accounts…"), body "Nothing on this computer matches." No actions.
- Footer start: "Searched this computer".
- Then state 6 (results) or state 9 (none).

### 9. No results anywhere
- Trigger: local 0 and every server asked returned 0.
- List: empty state, icon `search`, title "No mail matches", body "Nothing on this computer or on Gmail matches this search." (three or more Accounts: "…or on your accounts' servers…"). Actions: "Clear search" (Esc).
- If matches exist in Trash or Spam: an extra action "Search Trash and Spam" (state 15).
- Footer start: "Searched this computer and Gmail".
- Reader: blank.

### 10. Offline
- Trigger: no network, or every Account in scope is offline.
- List: local results as usual. With 0 local results: empty state "No mail matches", body "Nothing on this computer matches. Connect to the internet to search Gmail too."; action "Clear search".
- Footer start: `wifi-off` icon, "Offline. Searched this computer only."
- When the network comes back while the search is open, server search starts by itself (state 5).
- One Account offline, others online: footer start "Searched this computer and Gmail · Work is offline".

### 11. Server problem (per Account; footer only, results stay)
- a. Server error: `alert` icon, "Gmail search did not work. Results are from this computer only." Footer action "Retry".
- b. Rate limit (`Server` with `retry_after`): "Gmail asked Hyperbox to wait. Search again at 09:52." Footer action "Retry" (disabled with a countdown until `retry_after` ends).
- c. Sign-in needed: "Sign in to Work to search its server." Footer action "Sign in" (opens the password prompt, `triage.md` health states).
- d. Server cannot do the query: "Gmail cannot search for is:automated. Results are from this computer only." No action.
- Tone: `warning` for a, b, c; neutral for d. Two problems at once: the most serious one shows, with "· 1 more" and a tooltip that lists all.

### 12. Query does not parse
- Trigger: `query::parse` gives `Error::Invalid`, shown only after a 1 s pause, Enter, or a finished token (space). Never while the user types the token.
- Field: the bad chip (or the bad word) has a `danger` outline; its tooltip is the parser message.
- List: keeps the last valid results.
- Footer start (`danger` tone, `alert` icon): the parser message, for example "\"after:soon\" is not a date. Use a date like after:2026-01-31."
- Reader: unchanged.

### 13. Very many results
- Trigger: more than one page.
- List: rows page in as the user scrolls (skeleton rows at the end while a page loads). Meta "1,000+ results" over 999.
- Group 2: the first 50 server results; then a row "Show more from Gmail".
- No message asks the user to refine. Chips make it easy.

### 14. A result that is not on this computer
- Trigger: the user selects a group 2 row with the `globe` icon.
- Reader: the ThreadHeader from the server data and one skeleton card; status line "Downloading from Gmail…".
- Done: the Thread is saved in the store and shows as normal. The row loses the `globe` icon.
- Failed: reader empty state, icon `alert`, title "This thread did not download", body "Gmail did not answer. Try again.", action "Retry".
- Offline: reader empty state, icon `wifi-off`, title "Not on this computer", body "Connect to the internet to open this thread."
- Actions (Archive, Star …) on such a row download the Thread first, then act. The toast says the action as usual.

### 15. Trash and Spam
- Trigger: the query has no `in:` term, and Trash or Spam have matches.
- List: after the last row of group 1 (or as the extra action in state 9), a quiet row: "%n more in Trash and Spam" with the action "Show". Show adds the matches from Trash and Spam to group 1 (in place, newest first) and adds a removable chip "Trash and Spam".
- With an `in:trash` or `in:spam` term: those Folders only, no extra row.

### 16. Search in one Account or one Folder
- Trigger: search starts from a Folder or one Account (rule 4).
- Field: a scope chip first: Folder name with its Account dot ("Legal"), or Account name with its dot ("Gmail"). It is not typed text. Backspace on the empty field selects it, a second Backspace removes it.
- Footer: only the Accounts in scope ("Searched this computer and Gmail").
- Empty state body: "Nothing in Legal matches this search."

### 17. Clear, and go back
- Clear button (x in the field): text and typed chips go; the scope chip stays; focus stays in the field; state 2 (the previous list shows again).
- Esc in the field with a query: as Clear, and focus moves to the list (the previous selection).
- Esc in the field without a query: focus moves to the list.
- Esc in the results list: focus moves to the field, its text selected.
- A rail item or `G` key: search ends; that place opens.
- After search ends, rule 8 applies: the same list, scroll, selection and reader as before `/`.

## 6. Highlighting

- Rows: every match of a free word (word start) in sender names, subject and snippet, on `highlight`; text keeps its color. `from:` and `to:` values highlight the matched name. Operators like `has:attachment` highlight nothing.
- Reader: matches in the Message bodies (plain text and HTML) on `highlight`. The Messages that match are open. The first match is scrolled into view, below the ThreadHeader.
- Server rows (group 2) highlight the words that are in their server snippet.

## 7. Keyboard

| Key | In the field | In the results list |
| --- | --- | --- |
| `/` | select the text | focus the field, text selected |
| `Enter` | ask the server now; select the first result | open: focus the reader |
| `Down`, `Tab` | select the first result | next result |
| `Up` | — | previous result; from the first, back to the field |
| `J` `K` | (typed as text) | next / previous result |
| `Backspace` (empty field) | select the last chip; again: remove it | — |
| `Esc` | clear and leave search; without a query, go to the list | back to the field |

## 8. Success measures

- Local results on screen within 50 ms after the 150 ms pause, on 100,000 Messages.
- 0 cases where a local row moves after server results arrive (a test with a slow fake server).
- A not-downloaded result opens in under 2 s on a normal connection.
- 0 error states without a cause and a next step. 0 red errors while a token is still being typed.
- Leaving search restores the exact selection and scroll position (a test).

## 9. The interim build today (from reading `crates/app/qml/AppShell.qml`, HB-045 part 1)

These explain why the owner sees search as "broken". Not a build request now (search is built after the MVP).
- Each query sets `currentIndex = -1`; when search ends, the newest thread opens, not the one you had.
- The parser error shows in red at once, also while `after:` is half typed.
- No word-start match: "fl" gives "No mail matches" until "flight" is complete, so the empty state flashes while typing.
- The result count is the number of loaded rows (pages of 200), not the total.
- A chip forms only from a token at the end of the text with a trailing space; `from:"Sam Lee"` does not become a chip.
- Server search is not there; the footer says so ("Searched this computer").

## 10. Artboards for the Designer (HB-054)

Existing artboards **Search** and **SearchEmpty** must change: both promise server search with copy that this spec replaces.

| # | Artboard | States | Exists |
| --- | --- | --- | --- |
| 1 | Search: results while typing | 3, 4, highlights, chips | Search (update: copy, group headers) |
| 2 | Search field states (one artboard, a lever) | 1, 2, 3, chips, invalid chip, scope chip | no |
| 3 | Searching the server | 5 | no |
| 4 | Local and server results | 6, 7 (both group headers, `globe` rows, "· 4 more on the server") | no |
| 5 | No local results, searching | 8 | no |
| 6 | No results anywhere | 9 (with and without "Search Trash and Spam") | SearchEmpty (update copy and actions) |
| 7 | Offline search | 10 (all offline, one Account offline) | no |
| 8 | Server problems (footer lever) | 11 a–d | no |
| 9 | Query does not parse | 12 | no |
| 10 | Very many results | 13 (paging skeleton, "Show more from Gmail") | no |
| 11 | Opening a result that is not downloaded | 14 (downloading, failed, offline) | no |
| 12 | Trash and Spam row | 15 | no |
| 13 | Scoped search | 16 (Folder chip, Account chip) | no |
| 14 | Reader with matches | step 5, section 6 | no |

New or changed parts for the design system: a list group header (title and count), a footer status with an action link, a scope chip (name plus Account dot), an invalid chip, a "not downloaded" row marker. Narrow-window versions follow the P2 rules.

## 11. Engine needs for the CTO (HB-055)

| Need | For states |
| --- | --- |
| Prefix match for the last word (FTS5 `word*`), within the 20 ms budget | 3, 4 |
| A total count of matching Threads, capped at 1,000 | 4, 7, 13 |
| A match snippet (FTS5 `snippet()`) and the matched terms per row | 3, 6 |
| The Messages of a Thread that match, for the reader | step 5, 14 |
| A count of matches in Trash and Spam, and a query flag to include them | 9, 15 |
| `MailSource::search(query, page)` (Gmail `q=`, IMAP `UID SEARCH` over every mailbox) with a mapping from `Query` and a "cannot do" answer per part | 5, 6, 11d |
| An engine search API: local result now; per-Account server events (started, page, done, failed with the error kind); cancel by a newer query | 5, 6, 8, 11 |
| Server result rows without storing them: sender, subject, date, snippet, Account (Gmail `format=metadata`, IMAP `ENVELOPE`) | 6, 14 |
| Download one Thread on demand and store it; then normal actions | 14 |
| Errors by kind: `Offline`, `Server` with `retry_after`, `Auth` | 10, 11 |
| Scope by Account (`Term::Account`) and by Folder, also for server search | 16 |

## 12. Open questions for the owner

- Decided (`product/decisions.md`): local results as you type; the servers are searched after a 1 s pause, and their extra results show below.
- **Q2.** Show recent searches when the field is empty? Default: no.
- Decided: newest first only (owner, 2026-11-12: no Sort option).
