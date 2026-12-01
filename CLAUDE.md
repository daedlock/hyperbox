# Hyperbox: instructions for Claude and every agent

This file is the shared memory of the team. Every agent reads it at the start. `AGENTS.md` points here. When a rule or a lesson matters to more than one task, the session that learns it adds it here (in its PR).

**The name** (owner, 2026-11-28): the product is Hyperbox. Write "Hyperbox" in sentences; the lowercase `hyperbox` is the logo only. The domain is `hyperbox.email` and the app ID `email.hyperbox.Hyperbox`. Only external names keep the old name: the project folder (`~/code/projects/hushbox`), the D1 database `hushbox-booking`, the site repo `daedlock/hushbox-site` and the git history. Do not add the old name anywhere else (owner, 2026-11-30).

## Communication
- Write to the owner (Hossam) in ASD-STE100 Simplified Technical English, at least 80%. Task notes, ADRs and docs use it too.
- Never do a destructive action without the owner's approval. This includes deleting files and published artifact files, and any git operation that loses work. One exception: disk cleanup with `tools/disk_clean.py` needs no approval (see **Disk**).
- Commits: the owner approved local commits for the team workflow (2026-11-11). Never rewrite or reset history. Commit only on your own task branch. Push your task branch to the public GitHub repo `daedlock/hyperbox` (`origin`) and open its PR yourself (owner, 2026-11-19; the repo since 2026-11-29).
- **Commit and PR for every task** (owner, 2026-11-19). A task is not done until its work is committed on a task branch and a pull request to `main` on `daedlock/hyperbox` exists. This includes small fixes. The agent that does the task commits, pushes the branch, opens the PR and merges it; no other session does it. Give the PR link in the report (and in the project item if the task came from the board).

## The repo (owner, 2026-11-29)
All work, releases and the release workflow live in the public, open-source repo `daedlock/hyperbox`: it is `origin`. The private repo `daedlock/hyperbox-dev` is for project management only (see **Tasks**): never push code, commit or open a PR there. Its old code history is the remote `dev-archive`, for reading only. The repo is public: never commit personal data (the owner's addresses, real mail, screenshots of real accounts) or secrets; keys go in the gitignored `.env` (`.env.example`) or in GitHub Actions secrets.

## A task from the owner in a new session (owner, 2026-11-20)
The owner starts a normal session (thread) for each task or bug; there is no coordinating session. The project root (`~/code/projects/hushbox`) is always the `main` branch at `origin/main`: never edit, commit, switch branches or build there; it is where sessions start and where the tools run. Do not create a GitHub Project item for ad-hoc tasks or fixes asked for in chat: the PR holds the goal, diff, checks and status. The session does the whole task itself:
1. **Claim a slot**: in the project root run `git pull --ff-only`, then `python3 tools/slot.py claim <type>/<short-name>` (use `<type>/hb-NNN-<name>` when working on an existing board item). Work only in the printed path. Do not use a thread's "new worktree" option and make no other worktree.
2. **Do the work** with `tools/hb.py` (see Efficiency). For QML, no builds: `hb.py qmltest`, `hb.py capture`.
3. **Merge without waiting** (owner, 2026-11-21): commit, push, open the PR and merge it at once; do not wait for the owner's "merge". Merge `origin/main` into the branch first if GitHub says it conflicts. Set the board item Done if the task came from the board. Then in the background run `python3 tools/slot.py warm` and `python3 tools/disk_clean.py --apply`. Do not merge when the work is not finished, when a check you ran failed, or when a decision for the owner is still open: then report and wait.
4. **Show the owner**: end the report with the PR link and the command that opens this version: `cd <slot> && python3 tools/hb.py run`. Say what to look at and ask each question or decision directly in the chat thread. A change the owner wants after the merge is a new PR.
A review, when the change needs one, runs in the same slot (`slot.py join <branch>`). Use a sub-agent only for a separate part of the work, in its own slot; at most 2 cargo-heavy agents run at once on the machine.

## Start of a session
1. Read `README.md` (repo map) and `CONTEXT.md` (glossary).
2. Open the task in `daedlock/hyperbox-dev` (see **Tasks**) only when the owner names an `HB-NNN` task or asks you to pick a planned Todo task: `gh issue list -R daedlock/hyperbox-dev --search 'HB-NNN in:title'`, then `gh issue view <number> -R daedlock/hyperbox-dev --comments`.
3. Read the ADRs in `docs/adr/` that your task touches (dated records: a file one cites under `product/`, `design/` or `tasks/` is in git history before `22f6d1c8`). They are decisions: follow them, or stop and report why one is wrong.
4. For design or UI work, open the design artifacts (see **Design lives in artifacts**).

## Roles (owner, 2026-11-11; updated 2026-11-20)
A session does the role the owner gives it; without one, it does the whole task (see "A task from the owner in a new session").
- **Builder**: one task, in one slot, one crate where possible. Change only the files the task needs.
- **Reviewer**: checks a finished task against its "Done when" list, the contracts and these rules, with evidence, in the task's slot.
- **Designer**: owns the Hyperbox Screens canvas, the Hyperbox UI design system and the Hyperbox Brand book (all claude.ai artifacts). Every new screen, screen change or new component variant starts as an artboard (or a design-system page for a reusable part), the owner sees its renders, and it is published before anyone builds it.
- **Product manager**: owns features and user journeys: what a person wants to do, every step and state on the way, and what "done" means for them. Writes journey specs before design starts.

## How work moves (owner, 2026-11-11)
1. **Product**: a journey spec in the task's project item or PR — who, goal, steps, states (empty, error, offline, slow), success measure. Owner approves. Specs, plans and tasks never go in the repo: the repo holds code and what stays true with it (ADRs, CONTEXT.md, install and release docs). A spec that the code must remember becomes a comment with its reason, or an ADR.
2. **Design**: artboards for every step and state on the canvas, renders shown to the owner, published. Artboards are the source of truth.
3. **Plan**: exact "Done when" checks (in the PR, or in a project item for planned backlog work); contracts and ADRs where needed.
4. **Build**: in a slot, evidence in the PR.
5. **Review**: spec, contracts, rules; data-safety code gets an interrupted-case experiment.
6. **Merge and accept**: the session merges its own PR (see "A task from the owner in a new session"); then the look is checked against the artboard and the journey is walked in the running app.
- **Disk** (owner, 2026-11-20: do it without asking). Every agent runs `python3 tools/disk_clean.py --apply` at session start, after each merge, before it starts builders, and when `df -h /home` shows less than 100 GB free. It removes idle worktrees whose commits are all in `origin/main` and that have no uncommitted work, deletes the `target/` of worktrees idle for a day, and prunes old test binaries. It never touches the main checkout, a worktree that a process uses, uncommitted work or unmerged commits. Run it without `--apply` to see the plan. Also delete your own scratch checkouts and files in `/tmp` when you finish. Do not ask the owner before these steps; report what was freed.
Ask the owner questions directly in the chat thread. Do not use a "Questions for the owner" project item.

## Artboards are the source of truth (owner, 2026-11-11)
- Before you build or change any UI (a screen, a pane, a component variant), open its artboard on the Hyperbox Screens canvas and the matching design-system page. Build what they show: layout, copy, states, every theme. Name the artboard in your PR description.
- No artboard yet: stop and ask the owner; the designer makes it first.
- A difference between the QML and the artboard is a bug in the QML, unless the designer changes the artboard. Never "fix" a design in QML only.
- **Contracts**: `crates/core/src/contract/` (docs/adr/0006). A contract changes only with the owner's approval. If a contract is wrong, stop and report it to the owner; never work around it.
- **Done means verified.** The evidence is a commit and a PR (see Communication), a green CI run on the branch plus what you saw in the running app. A check that did not run is not ticked.

## Builder self-check (from the wave 1 reviews)
Check these before you set `review`; reviewers found each of them once.
- Errors: every failure maps to the contract kind that says what the app does (`Auth`, `Offline`, `Server` retry, `Rejected` never retry, `CursorExpired` full sync). A retried permanent error is a bug.
- Batches stop at the first error; nothing fires hundreds of requests after a 401.
- Untrusted input (mail bytes, server JSON, user queries) never panics and never reaches SQL, headers or FTS syntax unescaped. A fuzz-style test exists.
- Network clients: rustls only, no redirects to other hosts, no URLs, tokens or ids in error text.
- Mail heuristics get tests for both sides: real personal mail must not be caught (list posts rewritten for DMARC, Proton headers), and real machine mail must be caught.
- Code that deletes mail (a sweep, an expunge, a move) gets a test of its worst interrupted case: cut off mid-way, offline, restarted, with an old cursor. Two reviews found mail loss that every normal test missed.
- A contract value that can mean two things is a bug: if `None` could mean "unchanged" or "unknown", ask the owner to split it.
- Each new test can fail: break the code once and see it fail.

## Efficiency
- **At most 3 builders at once** (owner, 2026-11-11). More makes every test, capture and bench run slow for everyone.
- **Do not stop part-way** (owner, 2026-12-01). A large task may merge in parts, but the session keeps working until the whole task is done, and reports at the end. Stop early only for a decision that is the owner's.
- **No mid-task changes.** New requests during a task go to a follow-up task, unless the owner asks otherwise.
- **Shared compile cache.** Builds use sccache (`.cargo/config.toml` sets `rustc-wrapper`), so a new worktree reuses compiled crates. If `sccache` is missing, run `cargo install sccache --locked`. `~/.config/sccache/config` sets a 30 GiB cache and strips the slot paths, so C++ from cxx-qt is shared between slots.
- **Build slots** (2026-11-20). One slot per task, not one worktree per agent: a slot keeps its warm `target/` (a new slot's first build takes about 2.5 min, a fresh worktree over 10 min). Each task starts in a slot: `python3 tools/slot.py claim <task-branch>` prints the path of a free slot on a new branch from `origin/main`. The reviewer and every fix round of that task work in the same slot: `python3 tools/slot.py join <task-branch>`. The agent works only in that path. After each merge, run `python3 tools/slot.py warm` in the background, so free slots build `main` before the next agent comes. `tools/slot.py list` shows the slots. Make no other worktrees; use one only when no slot is free.
- **Fast builds: use `tools/hb.py`** (2026-11-20). It runs cargo niced with 4 jobs and prints each step's time.
  - `hb.py check` type-checks only the crates your branch changed (`cargo check --tests -p …`): no code generation, no link. Search for every call site before the first check.
  - `hb.py build capture` (or `app`, `bench`) builds only the binary you name. Never `--bins` or `--workspace`: each binary links all of Qt, and one workspace compile took about 5 min under load.
  - **QML needs no build.** `hb.py qmltest tst_Name`, `hb.py capture driver.qml out.png` and `hb.py run` read QML from the source folders (`HYPERBOX_QML_SOURCE=1`, debug builds). After a QML edit, run the command again (about 1 s). A build is needed only for Rust changes; a QML edit in a build reruns qmlcachegen on every file (about 1 min).
  - `hb.py test <crate> [filter]` runs one crate's tests.
  - QML tests, captures and `hb.py run` start on a private D-Bus (`tools/dbus/session.conf`, no services). Never run a test copy of the app on the desktop's session bus: a running Hyperbox owns the bus name, and the copy waits (33 min lost in HB-268).
  - Never stop or restart the sccache server (`sccache --stop-server`): every running build then compiles without the cache.
- **Dev profile** (owner, 2026-11-30). A debug build is the `Devel` profile: app ID `email.hyperbox.Hyperbox.Devel`, its own data, settings and keyring items (`hyperbox_core::profile`), so `cargo run` runs beside the installed release and never touches its data. `HYPERBOX_PROFILE` in `.env` picks another profile, or `release`. Code that names the app ID, a data, config or cache folder, Qt's organization or a keyring name uses `hyperbox_core::profile`, never a literal.
- **No checks unless the owner asks** (owner, 2026-11-11: "dont run the checks now at all! we run it on demand after i ask you"). Builders run only `cargo fmt --all` and build what they need to run the app; they may run the one test they are writing. No workspace tests, clippy, visual checks or bench, locally or in CI, until the owner asks; then the session the owner asks runs them (CI is `workflow_dispatch` only). Verify by using the running app.
- Iterate with `cargo test -p <your-crate>`; run the full workspace checks once at the end. Several builders share one machine.
- Read only the files your task needs; the contracts and the owner's request (or the project item, if one exists) are the spec.
- Ask the owner (stop and report) when a contract blocks you; do not build a workaround that a later round must undo.

## Design lives in artifacts (owner, 2026-11-20)
The design is not in this repo. It lives in claude.ai artifacts on the owner's personal account:

| Artifact | URL | What |
| --- | --- | --- |
| Hyperbox UI | https://claude.ai/artifact/HW2ko1JQ9r1dq69Ue3k1vf | The design system: tokens, components (README, preview, `components/bundle.js`, `bundle.css`), the brand book README. |
| Hyperbox Screens | https://claude.ai/artifact/4Y1kPZ8vNh3LLCH2FPw7nL | Every screen and state as an artboard (`project/<Name>.dc.html`). The source of truth for UI. |
| Hyperbox Brand | https://claude.ai/artifact/1eg3c19M1vYbHsxLLs1JNX | The brand. **Current: Hyperbox** (owner, 2026-11-28): page "Hyperbox brand (current)", artboard "Hyperbox brand · hand-off" (name, icon, glyphs, colour, type, rules) and "The icon in use"; the files are in the canvas under `project/hyperbox-brand/`. Every page marked "Deprecated" (the old envelope bird and brand book, the Hyperbox explorations) is a record only. |
| Archive | https://claude.ai/artifact/MSf2DD5sCXK6A6wwRVooeU, https://claude.ai/artifact/W3mkVeKRNpUd1gYX2J9JKX, https://claude.ai/artifact/69KeN3hRSR1cVWWMv9bTgf | The first approved screens, the QML spike verdict, the early directions. Do not use for new work. |

- **Read** an artifact with the Artifact tool (`read`; a file with `path`). Never guess a value: read the token, the component README or the artboard.
- **Change** one: read the files you change, edit them in your scratchpad, publish to the artifact's `url`. A publish without `url` makes a new artifact. Never remove a published file without the owner's approval. Show the owner the artboard link; the owner approves before anyone builds it.
- **Tokens and icons that the code builds from** are copies in `crates/tokens/data/` (`tokens.json`, `icons.js`: the `ICONS` and `BRANDS` tables of `components/bundle.js`). A design change to them updates those copies in the same PR, then `cargo run -p hyperbox-tokens --bin hyperbox-gen-theme` regenerates `Theme.qml` and `Icons.qml`.
- **The color rules** (AAA text, non-text contrast) are `hyperbox-tokens`' `audit` tests: `python3 tools/hb.py test hyperbox-tokens audit`.
- Make a new artifact only when a task tells you to; add its URL to this table in the same PR.
- The landing page is the separate repo `daedlock/hushbox-site`.

## Tasks (updated 2026-12-01)
- **Project management happens in the private repo `daedlock/hyperbox-dev`** (owner, 2026-12-01). The public repo `daedlock/hyperbox` has no task issues: its issues are public. A task is an issue in `hyperbox-dev` with `HB-NNN` at the start of its title, on the [private Hyperbox project](https://github.com/users/daedlock/projects/4) board. Use `gh issue` (`create`, `view`, `comment`, `edit`) with `-R daedlock/hyperbox-dev`; put evidence and notes in comments, not in edits of the body. Older items on the board can still be draft items: convert one to an issue in `hyperbox-dev` when you work on it.
- A PR in `daedlock/hyperbox` names its task as `daedlock/hyperbox-dev#N`. Only people with access to `hyperbox-dev` see the link; write nothing private in the public PR.
- Do not create a GitHub Project item for ad-hoc tasks or fixes asked for in chat: the PR holds the goal, diff, checks and status.
- Use `hyperbox-dev` only when working on an existing `HB-NNN` backlog item or when the owner asks to track a planned item. Set its board Status (In Progress, Review, Done) with `gh project item-edit`; to change a body, read it into a file first and write only when that read succeeded (see Lessons). Keep private planning details in `hyperbox-dev`.
- Do not log time or add `## Time` sections. Ask the owner questions in chat, not in a separate board item.

## Design rules (from the owner)
- Look: Vercel/Geist monochrome, polished like Linear, dark-first, one electric-indigo accent. Radii 4/6/8/12/16. Accounts show a colored dot.
- Keyboard: full keyboard support, but not a "keyboard-first" look. Shortcuts show only in tooltips, menus, the palette and the `?` sheet.
- Color: author every color in OKLCH. Never use rgba or hex in tokens. Text is AAA (7:1) on every surface. The `hyperbox-tokens` audit tests must pass.
- System theme: make the palette from the desktop accent color (docs/adr/0005).
- Design every state: hover, pressed, focus, selected, disabled, loading, empty, error.
- Glossary words are lowercase in UI copy (account, thread, folder, draft), except proper names (Unified Inbox, Outbox).
- Copy: no contractions ("could not", "you are"); "Hyperbox" is the subject when the app did or could not do something, never "we"; the provider by name when it did something ("Gmail asked Hyperbox to wait."); "you" only for the person's own state or step. A toast is one short sentence with no final period; errors say what happened, then the next step.
- **The design council runs only when the owner asks for it** (owner, 2026-11-20). A design change is complete when the owner approves its renders. When the owner asks for a council, all five members (product, UI/UX, motion, color, typography) score it against the hard gates of the council brief (in git history: `design/review/council-brief.md`), and each round goes in the PR (or the task's project item if one exists).

## Engineering rules
- Clean, modular, reusable code. No slop: no dead code, no speculative options, comments only where they say why.
- **No private task numbers in code** (owner, 2026-11-30). The repo is public and the board is private. Code and comments never name a task number (`HB-NNN`) or a private plan id (a slice such as `P-18a`, a program such as `P8`): a comment says the reason in words. The task number goes in the commit message or the PR.
- **Think Qt/QML, not web.** The product is the QML app; the React/CSS design system is the reference only.
- **Layouts, not geometry.** RowLayout/ColumnLayout/GridLayout, anchors, padding and spacing. No hand-computed `x`, `y`, `width`, `height`, except in a modal or a case the ADR names (docs/adr/0003).
- **GPU and frame rate.** Everything renders on the GPU through RHI with the threaded render loop; every frame fits the display refresh (240 Hz on the dev machine: 4.17 ms). docs/adr/0002, 0004.
- **UI work:** look at the running app in the states you touched. Visual checks and speed runs (`tools/bench.py`) run when the owner asks.
- **Rust checks** run in CI: `cargo fmt` is the only local one.
- **No real accounts, passwords, tokens or mail** in code, tests or tool runs. Tests use fakes (fake HTTP/IMAP servers, written fixtures with example.com addresses).

## Lessons (read before you repeat them)
- Captures of overlays can catch the enter animation mid-fade. A QML capture driver must wait for overlay `opened`/animation end before it grabs (HB-140).
- Input tests with QML synthetic events (TestEvent, QQuickItem events) can pass while real input fails: WebEngineView takes wheel events before QML handlers above it, and real touchpads send phases and pixel deltas. Test scrolling and pointer work through the platform path (QWindowSystemInterface) or a nested Wayland compositor with injected input; never move the owner's real pointer (2026-11-12).
- A trailing icon (Select chevron, clear button, menu arrow) is pinned to the container's right padding, never placed after the text: the text fills the free width and elides. Test the icon's right edge for a short and a long value (owner, 2026-11-12).
- Scrolling: Qt's Flickable turns each wheel notch into a kinetic flick, which feels artificial. Use `WheelScroller` (Hyperbox.Ui foundation): its WheelHandler needs `acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad` (Wayland touchpad events are synthesized-by-system; Qt's default is Mouse only, and Chromium then keeps them); touchpad 2.5 px per finger pixel with GTK 4's glide; wheel notches as eased steps (h^(2/3)). A MouseArea overlay with `acceptedButtons: Qt.NoButton` still steals presses from the controls below; use an Item with a WheelHandler (HB-098).
- Provider limits change. Gmail's quota changed on 2026-05-01 (6,000 units per user per minute; a message with its body is 60 units), and our sync used the old table: the owner's first real sync never finished. Check the provider's current quota page before you write sync code, and give every client a rate limiter (`crates/gmail/src/quota.rs`).
- Screenshots cannot see a dead click. A collapsed message did nothing on click because the screen never handled `MessageCard.expandClicked`, and every pixel check passed. When a screen uses a kit component, handle each of its signals or name the task that will. A QML test clicks each control the screen wires (the real button, not the signal) and checks the result. The PM's journey walk (step 6) clicks everything in the running app.
- Tests can pass while the screen is broken (a stretched empty state, panes that shift when a pane hides). After any UI change, capture the real screen in the states you touched (`hyperbox-capture` with a small driver QML) and look at it.
- Undo a break-check with the reverse edit, never with `git checkout -- <file>`: that also throws away your other uncommitted changes in the file (it happened once).
- After a break-check, the restored file must get a new modification time (an edit does; a copy from a backup may not). Otherwise cargo keeps the broken build and tests look flaky (it happened once).
- Cargo does not compile C++ again when Qt changes. Each cxx-qt build script compiles Qt's inline headers into its package, and it runs again only when its own files change. After the Qt 6.11 → 6.12 upgrade (2026-11-21), the old cxx-qt-lib objects linked with new app objects. One inline Qt class then had two layouts, and the app crashed in `QList::append` (2026-11-28). `tools/hb.py` and `slot.py warm` keep the Qt version in `target/qt-version` and clean the cxx-qt packages when it changes; a plain `cargo build` does not do this. If a crash is inside inline Qt code (QList, QArrayDataPointer) after a system upgrade, examine this first.
- Under heavy CPU load (several builders compiling), a capture can catch an overlay mid-fade (seen once: Tooltips, system-light). Run a failing case again alone before you call it a regression.
- A new QML file in `crates/app/qml` goes in the `qml_files` list of `crates/app/build.rs` (the kit crate registers its files itself). `hb.py qmltest`, `capture` and `run` read QML from the source folder and find the file anyway; only a compiled build (`cargo run`) then fails with "X is not a type". After you add an app QML file, start the compiled app once with `--demo` (2026-12-01).
- QML tests (`tst_*.qml` in `crates/ui/tests` and `crates/app/tests/qml`) pass when they print nothing. Check that a new test can fail: break it once.
- A Popup (ToolTip, Menu, Drawer) makes its `contentItem` and `background` when the popup is made, not when it opens. A part that every control holds (a tooltip card) goes in a Loader with `active: control.visible`; a hidden part that is costly (a Shape, a ShaderEffect, a Repeater of rectangles) is made only while visible (HB-137: 35,000 objects at start, 0.47 ms per tooltip).
- The kit `Select` makes its list on the first open and keeps it: `select.list` is null until then. A test opens it (a click, Space, Alt+Down) before it reads `list` (booking performance pass, 2026-11-28).
- Capture every page and state, not only the ones with an artboard. Booking shipped with three collapsed pages (the week, the free times and the page card fell to ~100 px beside a form) because only the 39 artboard boards were captured. `crates/app/tests/capture/BookingApp.qml` opens every booking page at any window size (`Hours-dark-1890x992.png`) and prints `layout:` lines for overlaps, text wider than its box, parts squeezed or spilling out of their card (2026-11-28).
- A component that can sit in a RowLayout has its own `implicitWidth` and a `Layout.minimumWidth`. A drawing with neither gets what its neighbours leave: a nested layout fills by default and takes the row.
- In a Qt layout, an item without `Layout.fillWidth` keeps its preferred width and never shrinks: its `Layout.minimumWidth` does nothing. A part that may give up width in a narrow window sets `fillWidth` with `maximumWidth` at its natural width (the bookings header ran out of a 1280 px window).
- QtCore `Settings` writes a changed property later, on a timer, and `sync()` does not write it. A driver that sets the app's settings before it loads Main uses `setValue()`: the booking captures showed the previous run's theme and layout (2026-11-28).
- In a Popup, `parent` is the popup's own parent (the window's overlay), so `anchor: parent` in a Popover places it against the window, off the screen: a dead click. Anchor a Popover to the control that opens it.
- A `T.TextArea` sets `implicitHeight: contentHeight` (as the Qt styles do). Without it, it keeps the height of one unwrapped line, and a text edit draws only the lines inside its height: a description showed its first line only.
- The app binary loads 266 libraries (about 75 ms) before `main()`. A launch of a running Hyperbox goes through D-Bus activation (`DBusActivatable=true`, `org.freedesktop.Application`), which starts no process; never add a second launcher binary (owner, docs/adr/0009).
- Set the desktop file name (`hyperbox::set_desktop_identity()`) before the QGuiApplication exists: it is the Wayland app ID that matches the window to its icon, and Qt registers it with the portal only at start.
- Closing a hidden window does not end a Qt app: it quits only when the last *visible* window closes. A quit path calls `Qt.quit()` (HB-136, the tray's Quit did nothing while the window was hidden).
- A QML singleton is made on first use. Touch it at load if it starts work (see `tst_DesktopTheme.qml`).
- A Behavior with a direction-dependent duration races its own bindings. For "instant in, eased out" colors, compute the duration from the Behavior's `targetValue` (HB-052, `Switch.qml`); Qt sets it before the animation starts. A State with a one-way Transition (`Attachment.qml`) also works.
- Text wrap passes: never shorten a line that holds one word, and use `Text.WordWrap`, or Qt breaks inside long words and addresses (HB-052 review).
- Never give a ListView a Transition (`add`, `remove`, `displaced`…), not even one with `enabled: false`, and never use `ListView.delayRemove` in a list whose model changes in batches. Qt 6.12 then parks the rows that an insert pushes out and can take one back for another index: a new search answer showed rows of the last one on top of the new ones, and rows with the wrong thread. List motion is the delegate's own: a fold of its height, a `Translate`, `ListView.onAdd` (`ListPane.qml`, `tst_ListPaneEdits`, 2026-12-01).
- Text is `Text.NativeRendering` (through `Label`); `CurveRendering` costs 4–6 ms per frame in moving lists. Lists set `reuseItems: true`.
- Qt picks the basic render loop on NVIDIA + Wayland (60 Hz animations); `hyperbox::configure_rendering()` asks for the threaded loop. Every app binary calls it first.
- Blocking work (D-Bus, files, network, SQLite) never runs on the GUI thread: use a thread and `cxx_qt::Threading` (see `desktop_theme.rs`).
- The mail store opens on a worker (`Startup`, `service::start_in_background`). In `Main.qml`, touch a singleton that uses the mail service (MailService, AccountSetup, Booking, DesktopNotifications, `Tray.start`) only behind `window.mailOpen`: a direct reference at load calls `service()`, which then waits for the store on the GUI thread. A store that does not open is a `Startup.problem`, never the demo (2026-11-30).
- A fixed CSS column in a RowLayout needs min = preferred = max; a nested layout fills by default (docs/adr/0003).
- Never bind a part's size to the `truncated` of a text in the same row. The account groups showed 3 colors when the name was cut and 5 when it fit: fewer colors let the name fit, 5 cut it again, and the layout's polish looped on the GUI thread (the app froze, "Application Not Responding", 2026-11-29). Change such a count in steps, with room to spare (`SidebarGroup` `colors.fit`), and test it across the edge (`tst_SidebarGroupColors`).
- A Repeater whose model is a JS array makes every delegate again when the array is built again, even with the same items. The mail groups showed their end state with no motion, because the shell builds `accounts` again on each toggle and each new mail. A delegate that animates gets a count model and reads its data by index (`Sidebar.qml` groups).
- The app rail (AppRail: Mail, Calendar, the account choice, More, Settings, the sidebar button) is in Main.qml, not in AppShell or CalendarWeekPage; the pages show only their panel. A test that drives AppShell without Main uses `crates/app/tests/qml/RailedShell.qml`, which wires the rail as Main does (sidebar redesign, 2026-11-21).

- A new WebEngineView draws its texture before Chromium has painted it. At full opacity, that empty texture is a transparent hole: on Hyprland the desktop showed through the reader each time a page loaded (owner, 2026-12-01). `HtmlBody` draws the page at opacity 0.998 over a backing of its background color: Qt Quick blends an item at 0.999 or less, so an unpainted texel shows the backing, never the desktop. Never remove a far view at once either: a card that opens above pushes the pages below far, and each page then loaded cold again when it closed (`MessageStack.farLife`).
- Qt WebEngine's `contentsSize` is not a page measure. It follows DOM changes, but not a growth that is layout only (images that load after the first layout, CSS): the reader cut such mail at its first height (owner, 2026-12-01). `HtmlBody` measures inside the page with an app script (`WebEngineScript.ApplicationWorld` runs while the mail's JavaScript is off): a `ResizeObserver` on the root, reported through the title with a per-view token. Offscreen captures cannot show this or the texture holes: run the capture on the GPU in a headless Weston (`weston --backend=headless --renderer=gl --socket=hbrepro`, then `WAYLAND_DISPLAY=hbrepro HYPERBOX_CAPTURE_PLATFORM=wayland hb.py capture …`).

- An object made from a QML `Component` keeps the context it was made in, and `createObject(parent)` or `incubateObject(parent)` makes `parent` its QObject parent too (setting `parent` later moves only the visual parent). A web page that must outlive its card (MessageStack's page pool) is made from the stack's component with the shelf as its owner, and only shows in the card; one made inside HtmlBody died with the card (2026-12-01).
- An item in a layout is not its final width until the window has drawn a frame with it: a card's HtmlBody is 200 px wide before its first polish. Work that depends on the width (a web page's first layout, taking a page laid out at the reader's width) waits for the window's `frameSwapped` (`HtmlBody.placed`); otherwise it lays out twice, and a page taken from the pool jumped 228 px (2026-12-01).

- Qt WebEngine frees a web view's texture when the window's scene graph stops (`sceneGraphAboutToStop`: the window is hidden, covered or on another workspace), and a still page sends Chromium no reason to draw again: the next redraw of the item (a layer, a hover) shows a black box. `HtmlBody` hides and shows the view on that signal, so Chromium draws a new frame. Reproduce with `Window.window.sceneGraphAboutToStop()` from QML and a redraw of the card (2026-11-21).

- Never write a project item body from a read that may have failed. GitHub's project API rate-limits when several agents use it (seen 2026-11-18), and a failed `gh project item-list` piped into a later `item-edit` wrote empty bodies to two items (HB-179, HB-180). Read the body into a file, stop unless the read succeeded and the file is not empty, then write. Draft items keep no edit history. Prefer one `item-list` per task, not one per edit.

- A Qt layout shares extra space by stretch factor only above each part's preferred size: a spacer with `Layout.minimumHeight: 24` starts from 24. CSS flex with basis 0 shares all of it, so a "2 parts above, 3 below" column sat 10 px lower than its artboard. Set the top spacer's height from the free space (AddAccount's first-run page), and compare text rows with the artboard's render (2026-11-30).
- A Shape whose dash pattern or offset changes re-strokes its path on the CPU and schedules a polish on every frame (the onboarding scene's marching dashes): StepDriver steps during that motion set `layout: false`. The offscreen capture window's animation clock runs ahead of the wall clock, so a still "at 1750 ms" can show a later frame (2026-11-30).
- A still capture shows the GUI thread's values: an `OpacityAnimator` runs on the render thread, and the off rows' pulse (`CalendarAccountOff`) never showed in a still at any time. Check an animator's look once with a static value, and its motion in the running app (2026-11-30).
- A change handler can run before the other bindings of the same change. The calendar page kept its old title after a step change: `onStepKeyChanged` saved `words` before `words` had read the new account. A part that shows "what was on show" binds to the live value while its key is current (`CalendarSetup.shownWords`), and a handler that changes a property such a binding reads waits with `Qt.callLater`, or Qt reports a binding loop (2026-12-01).
- Qt's `toHtml()` (and `getFormattedText`) does not keep a quote block or `<code>`: a `<blockquote>` comes back as 40 px margins and code as the system's fixed font by name. The composer's `RichTextFormatter` (Hyperbox.Ui, C++) writes and reads its own simple HTML, and the app's `compose::rich` turns it into the mail's parts; never send `getText()` or `toHtml()` of the body (2026-12-01).
- A Popup is not an Item. `property Item bookingEditor` threw "Cannot assign QObject* to QQuickItem*" for the compose sheet, so its More menu never opened; a property that can hold a sheet or a dialog is a `QtObject` (2026-12-01).
- A QML test with steps uses `StepDriver` (`crates/ui/tests/support`), never its own step Timer. It runs each step once (a TestEvent click or key runs a nested event loop, which fired hand-made timers inside their own step), waits for the layout polish before each step, and at the end waits for popups to close (a teardown mid-fade crashes Qt, HB-141). A step that samples a running motion sets `layout: false`. A hidden window runs no exit transition: show it again before a popup in it closes (HB-213).
- The design council scored HB-151 at 9.6–9.7, and the owner called it "really bad" (a full-window dim, a dashed upload box, a card over the text, crude file icons, an old background). Council agents grade the designer's reasoning, not the picture. The council follows hard gates, and the owner sees the renders before any publish or build (2026-11-13).

## Stack
Rust core, thin cxx-qt 0.10 bridge, QML UI, Cargo only. tokio + rusqlite (FTS5). New accounts use IMAP and SMTP. The Gmail API supports existing accounts. GPL-3.0-or-later. Edition 2024, rust-version 1.89.
