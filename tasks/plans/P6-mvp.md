---
id: P6
title: MVP — Hushbox with real mail, every day
---

## Goal
The owner uses Hushbox as a daily mail client on real accounts: add an account, read (plain and HTML), triage, write and send, find, and trust that nothing is lost. Everything else waits.

## Decisions (CTO, 2026-11-11; owner asked for an MVP plan)
- **IMAP and the Gmail API.** IMAP + SMTP accounts with a password in the keyring (Fastmail, iCloud, most providers, Gmail with an app password), and Gmail through the API with the owner's Google app in Testing mode (owner decision 2026-11-11, `product/decisions.md`). Outlook/Microsoft needs OAuth: not in the MVP.
- **Search stays as it is** (local, interim, HB-045 part 1). The full search journey is specified (HB-053) and built after the MVP.
- **Process holds:** PM journey spec → Designer artboards (council) → build → review → accept, but small steps: a builder may start on engine and plumbing work while the artboards for its screens are drawn.
- **Real data never mixes with the demo.** The demo runs only with `--demo`.

## Milestones
**M1 — Real mail you can read** (first daily use)
- HB-057 Real data: the store and queue on disk, Accounts saved, loops start at launch, `--demo` for the demo
- HB-058 Add an IMAP account: Welcome, the IMAP form with provider presets, a connection test, the first sync with progress
- HB-059 Folders and mailboxes: Inbox, Starred, Sent, Drafts, Archive, Trash, and each Account's Folders (FolderPanel), with counts
- HB-060 Read real mail: the HTML reader (ADR 0007, remote images off by default), attachments open and save
- HB-068 Add a Gmail account (OAuth, test users), when the owner's Google client file exists

**M2 — Write mail**
- HB-061 Compose, reply, reply all, forward → Outbox with undo send; send failed; a quit warning while mail waits
- HB-062 Drafts saved as you type (local), the Drafts mailbox, resume a draft

**M3 — Triage you can trust**
- HB-063 Undo for archive, delete and move (toast and Z); Move to folder (V); multi-select (X) with bulk actions
- HB-056 Context menu on threads and messages, from one action table (already a task)
- HB-064 Account health in the UI: offline banner, sign-in needed (IMAP password prompt), sync progress, errors in words

**M4 — Ready for every day**
- HB-065 Settings: Accounts (add, remove, name, color), Appearance (theme, density)
- HB-066 Install and run: desktop entry and icon, one command to install (Arch package), single instance
- HB-067 New-mail notifications from people (not Automated Messages)

## Team per milestone
- PM: one journey spec per milestone before its screens are drawn (first run; read; compose; triage; settings).
- Designer: artboards for every MVP state that has none yet (the PM's journeys list 48 steps without artboards).
- Builders: one task each, in parallel where crates and folders do not overlap.
- CTO: contracts, the bridge, merges, the running app restarted after every visible change.

## Build queue (CTO, 2026-11-11; owner: "keep working on all tickets until we finish ALL the ready to work! 3 at a time")
At most 3 builders. When one finishes, the next in this list starts. No checks unless the owner asks; a screenshot to the owner after each merged feature.
1. Running: architect (HB-097 slices: archive and threading, scrolling, hover), HB-065 settings slice 1, HB-082 loading box + older mail.
2. HB-109 every dropdown and menu works (owner: "dropdowns dont work anywhere"), right after HB-077 slice 2; then HB-110 (QML follows the HB-087 boards: 60ch, busy state, footer), then HB-106 UI kit showcase; HB-108 reply under a message after the designer's HB-107.
2b. HB-079 slice 2 (blank reader in the wait state, wording).
3. HB-083 plain-text mail (Geary items 6-8) + HB-060 slice 2 (web view exactly as tall as its content, short link URLs).
4. HB-096 fast edit loop: another session works on it (worktree hb-096-density); not in this queue.
5. HB-077 QML for the HB-069 components (unblocks HB-056, HB-063, HB-065 slice 2).
6. HB-080 builder part (sign-in browser pages into the loopback server).
7. HB-065 slice 2 (after HB-091 artboards).
8. HB-056 context menu (after HB-077), then HB-059 folders and mailboxes (after HB-085/086/095), HB-063 undo/move/multi-select.
9. HB-076 engine send now and Outbox ids; HB-075 IMAP test hang; HB-084 frame drops (with the architect's findings).
10. HB-062 drafts (after HB-088), HB-064 account health (after HB-089), HB-067 notifications (after HB-093), HB-094 one instance, HB-066 install.
Design queue (designer, one at a time): HB-091 → HB-087 → HB-089 → HB-088 → HB-086 (after HB-085) → HB-092 artboards.
Spec queue (PM): HB-085 → HB-095 → HB-093 → HB-092.
Not now: HB-078 (owner: later), HB-074 (brand session), HB-007, HB-008, HB-030, HB-046, HB-048.
