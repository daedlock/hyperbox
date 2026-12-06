# Contributing to Hyperbox

Thank you for your help. This file tells you how the code is set up, how to build and test it, and what a good change looks like.

## Before you start

- Read [`CONTEXT.md`](CONTEXT.md). It is the glossary: use its words in code and UI (account, thread, folder, draft, Outbox).
- Read the [decisions](docs/adr/) your change touches. They say why the code is the way it is. If one is wrong, say so in an issue before you change the code.
- For a large change, open an issue first, so that we can agree on the plan.
- To report a bug, use the bug report form. [docs/bug-report.md](docs/bug-report.md) tells you where the log and crash files are and what to remove from them.

## The repository

| Path | Content |
| --- | --- |
| `crates/core/` | `hyperbox-core`: the mail core and the contracts (`src/contract/`, [ADR 0006](docs/adr/0006-mail-core-architecture.md)). No Qt. |
| `crates/store/` | The local store: SQLite with FTS5 search. |
| `crates/sync/` | The sync engine: cursors, paging, retry, backoff, the action queue. |
| `crates/imap/`, `crates/gmail/`, `crates/graph/`, `crates/caldav/`, `crates/jmap/` | One backend per protocol: IMAP and SMTP, the Gmail API and Google Calendar, Microsoft Graph, CalDAV, JMAP. |
| `crates/backends/` | The composition root: builds the session of one account from its record and secrets ([ADR 0016](docs/adr/0016-provider-architecture.md)). |
| `crates/providers/` | Provider profiles (servers, sign-in, limits) and account discovery. |
| `crates/auth/` | OAuth sign-in and the secrets in the system keyring. |
| `crates/net/` | Shared HTTP transport, rate limits and backoff. rustls only. |
| `crates/mime/`, `crates/ical/` | Mail parsing and iCalendar (recurrence, time zones, invitations). |
| `crates/avatars/` | Sender photos and their offline cache. |
| `crates/booking/` | The client of the booking service, with a local copy and a queue of edits. |
| `crates/mcp/` | Agent access over MCP: keys, the access table, Recent activity, the tools, and the `hyperbox mcp` relay (docs/adr/0023). No Qt. |
| `crates/desktop/` | Reads the desktop's look (XDG portal, `kdeglobals`, matugen). Also the desktop entry, D-Bus service and icons (`data/`). |
| `crates/tokens/` | Design tokens: reads `tokens.json`, converts OKLCH to sRGB, writes `Theme.qml` and `Icons.qml`, and checks color contrast. |
| `crates/ui/` | `Hyperbox.Ui`, the QML component kit that screens are built from. See [`crates/ui/README.md`](crates/ui/README.md). |
| `crates/app/` | The app: QML screens, the cxx-qt bridge, and the dev tools `hyperbox-capture` and `hyperbox-bench`. |
| `crates/demo/`, `crates/conformance/` | Demo data, and the test suite and fakes that every backend passes. |
| `services/booking/` | The booking web service (Cloudflare Workers, D1). See `services/booking/API.md`. |
| `docs/adr/` | Architecture decisions. |
| `tools/` | Dev tools: `hb.py` (fast build, check, QML tests, captures), `bench.py` (frame times). |

The web domain is set in two places only: `HYPERBOX_DOMAIN` in `.cargo/config.toml` for the app (an environment variable of the same name wins at build time), and the `vars` in `services/booking/wrangler.jsonc` for the booking service. DNS and mail routing are in [`docs/domain.md`](docs/domain.md).

## Build and run

See [Build from source](README.md#build-from-source) for the system packages. Then:

```sh
cargo run -- --demo                         # the app with demo accounts; never touches real data
python3 tools/hb.py run                     # the same, with QML read from the source tree
python3 tools/hb.py run --fresh             # first-run setup, in a temp folder with its own keyring
```

`tools/hb.py` keeps the loop fast. It runs cargo with low priority and prints the time of each step.

| Command | What it does |
| --- | --- |
| `hb.py check` | `cargo check --tests` for only the crates your branch changed. |
| `hb.py build [app\|capture\|bench]` | Builds one binary. Each binary links all of Qt, so build only the one you need. |
| `hb.py test <crate> [filter]` | One crate's tests. |
| `hb.py qmltest tst_Name` | A QML test, with QML from the source tree: no build. |
| `hb.py capture driver.qml out.png [w h theme]` | Renders a QML driver offscreen to a PNG. |

QML changes need no build: run the command again. Only Rust changes need a build. QML tests, captures and `hb.py run` use a private D-Bus session, so they never meet a Hyperbox that runs on your desktop.

The README screenshots come from two capture drivers, so they stay true to the app:

```sh
python3 tools/hb.py capture crates/app/tests/capture/Readme.qml $PWD/docs/images/x.png 1440 900 dark   # and light
python3 tools/hb.py capture crates/app/tests/capture/ReadmeBanner.qml $PWD/docs/images/banner-dark.png 2560 880 dark
HYPERBOX_CAPTURE_TZ=Europe/Berlin python3 tools/hb.py capture crates/app/tests/capture/BookingApp.qml /tmp/BookAppHubDark.png 1440 900 dark
```

## What a good change looks like

- **Small and focused.** One change per pull request, with a clear description and a screenshot for UI changes, in the dark and the light theme.
- **`cargo fmt --all`** before you commit. CI runs clippy with `-D warnings` and the tests.
- **Tests that can fail.** Break the code once and see the new test fail.
- **Untrusted input never panics.** Mail bytes, server JSON and search queries never reach SQL, headers or FTS syntax unescaped.
- **Errors map to the contract.** `Auth`, `Offline`, `Server` (retry), `Rejected` (never retry), `CursorExpired` (full sync). A retried permanent error is a bug.
- **Mail is never lost.** Code that deletes or moves mail gets a test of its worst interrupted case: cut off midway, offline, restarted.
- **No real data.** No real accounts, passwords, tokens or mail in code, tests or fixtures. Use the fakes and example.com addresses.
- **Network clients** use rustls only, never follow redirects to other hosts, and put no URLs, tokens or ids in error text.
- **Logs** use the `log` macros (`log::warn!`), never `eprintln!`. A line names an account by its number, never by its address, and holds no subject, body, token or server id ([ADR 0018](docs/adr/0018-logs-and-crash-reports.md)).

### UI rules

- **Think Qt Quick, not web.** Use layouts (`RowLayout`, `ColumnLayout`, anchors), not computed `x`, `y`, `width`, `height` ([ADR 0003](docs/adr/0003-qml-component-rules.md)).
- **Every frame fits the display refresh.** Rendering is on the GPU through RHI with the threaded render loop ([ADR 0002](docs/adr/0002-gpu-rendering-and-shader-shadows.md), [ADR 0004](docs/adr/0004-native-text-and-threaded-render-loop.md)). Blocking work (D-Bus, files, network, SQLite) never runs on the GUI thread ([ADR 0008](docs/adr/0008-threading-and-responsiveness.md)).
- **Colors come from tokens**, authored in OKLCH. Text meets 7:1 contrast on every surface; `python3 tools/hb.py test hyperbox-tokens audit` checks it.
- **Design every state**: hover, pressed, focus, selected, disabled, loading, empty, error.
- **Full keyboard support**, but shortcuts show only in tooltips, menus, the command palette and the <kbd>?</kbd> sheet.
- **Copy**: short sentences, no contractions, lowercase glossary words (CLAUDE.md, "Design rules").

## License

By contributing, you agree that your contribution is licensed under the [GNU General Public License v3.0 or later](LICENSE).
