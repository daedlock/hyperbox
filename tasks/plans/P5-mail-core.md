---
id: P5
title: Mail core
---

## Goal
Real mail in Hushbox: Gmail and IMAP Accounts sync into a local database, and the Unified Inbox, Views, search and the reader read from it. Local-first, offline-safe, fast.

## Scope
Storage and search (FTS5), MIME parsing and building, the Automated Message rule, Gmail API, IMAP and SMTP, Google OAuth and the keyring, the sync engine and Outbox, and the bridge to the QML UI. Not in P5: the settings screens, Boards, filters that move mail automatically.

## Decisions
- Architecture and contracts: docs/adr/0006-mail-core-architecture.md. The contracts live in `crates/core/src/contract/`. Only the CTO (the coordinating session) changes them.
- Team (owner, 2026-11-11): the CTO session writes contracts, assigns tasks and merges. Builders work in their own git worktrees, one crate each. A reviewer agent checks every task against its spec and the contracts before merge.
- Every task that touches UI must show fidelity (`design/review/qml_diff.py`, `fidelity.py`) and speed (`design/review/bench.py`, frames within the display refresh) evidence before done.
- No real accounts or credentials in any test or tool run.

## Waves
1. HB-038 store and search · HB-039 MIME · HB-040 Gmail source (parallel; contracts in HB-037).
2. HB-041 IMAP and SMTP · HB-042 auth · HB-043 sync engine and Outbox.
3. HB-044 bridge to the UI · HB-045 Views and the Unified Inbox in the app.
