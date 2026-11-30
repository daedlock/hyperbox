# 0008: Threading model and responsiveness

Date: 2026-11-11. Status: accepted. Task: HB-098 (architect). Extends 0006 (local-first) and 0004 (frame budget).

## Decision

### Threads
| Thread | Does | Never does |
| --- | --- | --- |
| GUI thread | QML, bindings, layout; models apply a ready list of edits; `JSON.parse` of one open thread | SQLite, network, keyring, file IO, work over all rows |
| Render thread | draws (threaded render loop, 0004) | — |
| Mail runtime (tokio, 2 workers) | sync loops, network, the bridge objects' async work | blocking calls (they go to `spawn_blocking`) |
| Engine store (blocking pool, one mutex) | every write: sync pages, user actions, the queue | app reads |
| List reads (blocking pool, 1 connection) | `Service::list_read`: list pages, list reloads, search rows | writes |
| App reads (blocking pool, 2 connections) | `Service::read`: sidebar counts, thread reads, the calendar, the rest | writes (callers get `&dyn Store` only) |

- **Own read connections.** In real mode the app opens two more SQLite connections to `mail.sqlite` (WAL). A list reload or a thread read never waits for the engine mutex while a sync page (up to 200 Messages and their search index) is saved. The demo keeps its in-memory store and reads through the engine.
- **The list has its own connection** (2026-11-21). A folder click waited 2–5 s before its rows or skeleton showed: the sidebar counts (one count per folder of each account) run again after every sync change, a folder click starts a sync, and a read with both shared connections busy waited for the first connection only. Now the list reads on its own connection, and a shared read waits for whichever connection frees first.
- **Results come back with cxx-qt `Threading`** (`qt_thread().queue`). Every answer carries a number (reload) or an epoch (reader); an older answer that arrives later is dropped.

### List
- `ThreadListModel` reloads the loaded rows when the engine says Threads changed: the first change after a quiet time reloads after 30 ms (`Service::SETTLE`); while changes go on (a sync), at most one reload per 200 ms (`Service::BUSY`), and the changes in the pause become the next reload.
- A reload computes the sender name and Account color off the GUI thread. On the GUI thread, `edits(old, new)` turns the old order into the new one with runs of removals, runs of inserts and single moves: O(n) for new mail on top, a thread gone, a thread moved up. `data()` only reads.
- **Archive and trash are on the model** (local-first, 0006): the row leaves the list at once, then the engine runs. The Thread stays hidden from every reload that started before the engine finished; if the engine refuses, the row comes back and `notice` shows a toast.

### Reader
- The current thread comes from the list's current item, not from `currentIndex`: when the current row leaves the list, the next row becomes current at the same index (triage.md T1: the next older thread; at the end, the newer one), and only the current item changes. The reader shows a thread only when `ThreadReader.shown` is the current thread: never a thread that left the list.
- `ThreadReader` keeps up to eight thread snapshots within a 32 MiB content budget and reads the neighbors of the current row ahead, so J, K and the next thread after archive show in the same frame. A store change marks snapshots for that account for revalidation. A hit displays the last snapshot while SQLite supplies the current flags, memberships and bodies. Reads in flight are shared. A removed account or a confirmed missing thread loses its snapshot. A cold read failure ends the skeleton and offers Retry for that thread; a transient error during revalidation keeps the warm body visible.
- The preview remembers open and closed messages, recipient details, and plain-text quote folds for the last 32 conversations in this window. New messages use the unread/newest default. Downloaded bodies live in SQLite. The reader caches up to 16 prepared HTML documents within 8 MiB, keyed by source, message, image policy and theme. A body can begin rendering as soon as it has content and width. A slow download shows an inset placeholder after 250 ms. If the download stops, only the messages that still need a body show Retry. Reconnecting retries open messages. If Chromium refuses a cached document, use its plain-text MIME alternative or extract text locally from the HTML.
- Message cards are keyed by message id: a reload (read, starred) changes their data, never their text layout. Open cards get their text top down, about 6,000 characters per frame, so a long thread does not hold the GUI thread.

### Scrolling (slice 2)
- `WheelScroller` (Hyperbox.Ui) lies over the list and the reader (an Item with a WheelHandler, z above the content): it takes every wheel event over the view, also over HTML mail (Chromium keeps wheel events), and lets presses, clicks and hover through.
  - Touchpad (pixel deltas, Wayland scroll phases): the content moves 2.5 px per pixel of finger travel (GTK 4's `MAGIC_SCROLL_FACTOR`; at 1:1 the owner found the app slow next to GTK and browser windows). On the lift (`ScrollEnd`) it glides on with the finger speed of the last 150 ms and exponential friction 4/s (as GTK); a new swipe that stops a glide adds the glide's speed to its own (GTK's velocity accumulation, up to 6 times); fingers that rest before the lift do not glide; a press or a bound stops a glide. Wayland compositors send no kinetic events, so the app makes the glide (as GTK does).
  - The WheelHandler sets `acceptedDevices: Mouse | TouchPad`. Qt's default is Mouse only: touchpad events (source `MouseEventSynthesizedBySystem`) then went past the scroller, into Chromium's view (which keeps them) or to the Flickable (which does not move with `acceptedButtons: Qt.NoButton`). Nothing scrolled on a touchpad (2026-11-12).
  - `HYPERBOX_DEBUG_WHEEL=1` logs each wheel event as the platform sent it (phase, pixel and angle deltas, source, device) and each item Qt Quick offers it to; the last item offered is the one that kept it. `tst_WheelInput.qml` sends wheel and touchpad events through `QWindowSystemInterface` (the platform path, as the Wayland plugin does), not as QML synthetic events.
  - Mouse wheel: one notch moves the view height to the power 2/3 (GTK's step; 93 px in a 900 px reader), times the desktop's wheel lines / 3, eased over duration-fast (90 ms, out-cubic); notches in a row add up to one move.
  - Reduced motion: no easing, no glide.
- Before: Qt's Flickable turned one notch into a kinetic flick of 72 px with a 250 ms tail (measured: 57 px after 64 ms, 72 px after 260 ms), and HTML mail had its own wheel code (24 px lines). A mouse drag also moved the list and the reader: now only touch drags them (`acceptedButtons: Qt.NoButton`).
- `ScrollBar` (Hyperbox.Ui): a thin overlay bar (6 px thumb in line-strong, fg-subtle on hover; the design's `scrollbar-width: thin`), shown while the view scrolls and 700 ms after, while hovered or dragged; it fades out over duration-slow.

### Dev switches (never in the UI, never default)
- `HYPERBOX_DATA_DIR=<folder>`: the app uses that folder in place of the mail data in the profile's home folder (`~/.hyperbox`).
- `HYPERBOX_OFFLINE=1`: no Account loop starts and the keyring is not used; actions stay in the folder's queue. `hyperbox-bench` with `HYPERBOX_DATA_DIR` is always offline. `design/review/bench.py --data <folder>` runs the bench on a fresh copy of the folder and deletes the copy after.

## Why
Measured on a copy of the owner's real mail (1 Gmail account, 940 messages, 258 threads, the longest thread 50 messages with 48 unread and 180,000 characters), release build, 240 Hz, offline. Machine load 14–37 (other builders), so single frames are noisy; the stalls are not.

| Scenario | Before: GUI stall / latency | After |
| --- | --- | --- |
| open every thread in turn (J every 120 ms) | 995 ms stall; 30 of 50 opens shown, median 49 ms, max 329 ms | 309 ms stall; 48 of 48 shown, median 31 ms |
| open the 50-message thread and scroll it | 1,913 ms stall | 256 ms stall |
| archive the open thread (E every 400 ms) | the reader never changed (0 of 10) | 10 of 10, median 15 ms, max 110 ms |

- The old `currentThread` binding called `inbox.threadId(list.currentIndex)`: a function, so the binding ran again only when the index changed. Archive kept the index, so the reader kept the archived thread, which is still in the store (All Mail).
- The old reader rebuilt every card on every reload, and laid out all open text at once: 1.9 s for the long thread, and again 600 ms later when the thread was marked read.
- The old list diff searched each row from the top (O(n²)) and cloned the Account (with its settings) for each `data()` call of the sender and color roles.
- All app reads shared the engine's one mutex with sync writes.

## Limits and follow-ups
- One message with a very long body still lays out in one frame (a few hundred ms for 60,000 characters). Paragraph-level staging or a text layout off the GUI thread is HB-099.
- The engine reports "Threads changed" per Account, not which Threads; a reload reads all loaded rows (cheap off the GUI thread at 10,000 rows, see HB-084). Changed-thread ids need a `hyperbox-sync` Event change (HB-082 is in that crate now): HB-100.
- `service()` still starts on the GUI thread at first use (store open and migrations): HB-101.
