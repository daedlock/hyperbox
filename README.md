<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/banner-dark.png">
    <source media="(prefers-color-scheme: light)" srcset="docs/images/banner-light.png">
    <img src="docs/images/banner-dark.png" alt="hyperbox. Hyper fast email client for the modern human, written in Rust. Free and open source. For Linux and macOS." width="880">
  </picture>
</p>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0--or--later-5a49f0?style=flat-square" alt="License: GPL-3.0-or-later"></a>
  <img src="https://img.shields.io/badge/platform-Linux%20%C2%B7%20macOS-5a49f0?style=flat-square&logo=linux&logoColor=white" alt="Platform: Linux and macOS">
  <img src="https://img.shields.io/badge/Rust-2024-5a49f0?style=flat-square&logo=rust&logoColor=white" alt="Rust 2024 edition">
  <img src="https://img.shields.io/badge/Qt-6%20%C2%B7%20QML-5a49f0?style=flat-square&logo=qt&logoColor=white" alt="Qt 6 and QML">
  <a href="https://discord.gg/SWndJDP7tn"><img src="https://img.shields.io/badge/Discord-community-5a49f0?style=flat-square&logo=discord&logoColor=white" alt="Discord: the Hyperbox community"></a>
</p>

<p align="center">
  <a href="#features">Features</a> ·
  <a href="#screenshots">Screenshots</a> ·
  <a href="#install">Install</a> ·
  <a href="#keyboard">Keyboard</a> ·
  <a href="#architecture">Architecture</a> ·
  <a href="#community">Community</a> ·
  <a href="CONTRIBUTING.md">Contributing</a>
</p>

<br>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/dark-inbox.png">
  <source media="(prefers-color-scheme: light)" srcset="docs/images/light-inbox.png">
  <img src="docs/images/dark-inbox.png" alt="The Hyperbox window in the Islands layout: the app rail, the sidebar with three accounts, the Unified Inbox, and an open thread with a PDF attachment.">
</picture>

<br>

**Hyperbox** is a hyper fast email client for the modern human, written in Rust. It runs on Linux and macOS. It shows every account in one calm window, with a calendar and booking links beside your mail. It keeps your mail on your computer and works offline. The interface is Qt Quick, drawn on the GPU at your display's refresh rate. There is no Electron, and there is no Hyperbox server between you and your mail.

## Features

**One inbox for every account.** Gmail, Outlook, Fastmail, iCloud, Proton and any IMAP server in one Unified Inbox. Each account has its own color dot, so you can tell them apart at a glance. Open one account on its own when you need to.

**Local-first.** Hyperbox reads only its local store. An action changes the store first and the server after. Read, write, archive and search on a train; the Outbox sends when you are online again. Made a mistake? Press <kbd>Z</kbd> to undo.

**Search as you type.** Full-text search over all your mail runs locally on SQLite FTS5, so results come with each key you press.

**A calendar next to your mail.** Day, week and month views for Google Calendar, Microsoft 365 and CalDAV calendars. Drag to make an event, add guests and Google Meet, set repeat rules, and answer invitations from the mail that brings them.

**Booking links.** Share one link, and people book a time when you are free. Event types, working hours, questions and approvals are all set in the app.

**Keyboard-capable.** Every action has a key, and <kbd>Ctrl</kbd>+<kbd>K</kbd> opens a command palette for the rest. The keys stay out of the way: they show only in tooltips, menus, the palette and the <kbd>?</kbd> sheet.

**Private by design.** Mail is stored only on your computer. Passwords and tokens stay in the system keyring. HTML mail runs no JavaScript, and links open in your browser. One switch blocks all remote content, with a per-sender allow list. Hyperbox sends anonymous usage data, never your mail, and you can turn it off ([what it sends](#usage-data)).

**AI agents, on your terms.** Claude Code, Codex, Cursor and other MCP clients on your computer can search, read and organize your mail and calendar, with the access you give each agent in each account. It is off until you turn it on. Nothing goes to other people without you ([ADR 0023](docs/adr/0023-mcp-server-and-agent-access.md)).

**At home on your desktop.** Hyperbox follows your desktop's light or dark mode and its accent color (GNOME, KDE, and [matugen](https://github.com/InioX/matugen) palettes), or uses one of 10 stock themes (Catppuccin, Nord, Tokyo Night and others). Native Wayland, a tray icon that shows when mail waits, desktop notifications, and start at login.

## How Hyperbox compares

**Opens a mail in 17 ms, in one process.** Hyperbox lays out HTML mail with [litehtml](https://github.com/litehtml/litehtml) and draws it on the GPU itself, in the same frames as the rest of the window. Every other client on this list shows mail in a browser engine: Chromium, WebKit or Gecko. ([the measurements](docs/bench/README.md), [why litehtml](docs/adr/0022-mail-pages-drawn-by-the-app.md))

| | No browser inside<br><sub>HTML mail without Chromium, WebKit or Gecko</sub> | Native app<br><sub>not Electron or a web page</sub> | Mail | Calendar | Booking links | Your mail stays on your computer<br><sub>works offline</sub> | Linux | macOS | Free and open source |
| --- | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: |
| **Hyperbox** | ✅ | ✅ Qt Quick | ✅ | ✅ | ✅ ¹ | ✅ | ✅ | ✅ | ✅ GPL |
| Thunderbird | ❌ Gecko | ❌ | ✅ | ✅ | paid web service | ✅ | ✅ | ✅ | ✅ |
| Evolution | ❌ WebKitGTK | ✅ GTK | ✅ | ✅ | ❌ | ✅ | ✅ | ❌ | ✅ |
| KMail | ❌ Qt WebEngine | ✅ Qt Widgets | ✅ | in Kontact | ❌ | ✅ | ✅ | ❌ | ✅ |
| Geary | ❌ WebKitGTK | ✅ GTK | ✅ | ❌ | ❌ | ✅ | ✅ | ❌ | ✅ |
| Mailspring | ❌ Chromium | ❌ Electron | ✅ | ✅ | ❌ | ✅ | ✅ | ✅ | ✅ |
| Godwit | ❌ system web view | ✅ ² | ✅ | ❌ | ❌ | ✅ | ✅ | ✅ | ✅ |
| Superhuman | ❌ Chromium | ❌ Electron | ✅ | ✅ | paid | partly ³ | ❌ | ✅ | ❌ |
| Spark Desktop | ❌ Chromium | ❌ Electron | ✅ | ✅ | | ❌ ⁴ | ❌ | ✅ | ❌ |
| Notion Calendar | | ❌ Electron | ❌ | ✅ | ✅ | ❌ | ❌ | ✅ | ❌ |
| Morgen | | ❌ Electron | ❌ | ✅ | paid | ❌ | ✅ | ✅ | ❌ |

<sub>Checked on 2026-12-07 against each app's own site, docs or package. ¹ The public booking page runs on a hosted service (book.hyperbox.email) that reads the calendars you connect; your mail never goes there. ² Godwit's main window is drawn by its own toolkit; its reader and compose window are web pages. ³ Superhuman keeps the inbox on your computer, but needs its paid account and keeps some data on its servers. ⁴ Spark keeps your sign-in on its servers. A cell is wrong? [Open an issue](https://github.com/daedlock/hyperbox/issues).</sub>

## Screenshots

<table>
  <tr>
    <td width="50%">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="docs/images/dark-calendar.png">
        <source media="(prefers-color-scheme: light)" srcset="docs/images/light-calendar.png">
        <img src="docs/images/dark-calendar.png" alt="The calendar week view with events from three accounts.">
      </picture>
      <p align="center"><b>Calendar.</b> Every account's calendars in one week.</p>
    </td>
    <td width="50%">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="docs/images/dark-booking.png">
        <source media="(prefers-color-scheme: light)" srcset="docs/images/light-booking.png">
        <img src="docs/images/dark-booking.png" alt="Booking settings: the booking link, three event types and the hours.">
      </picture>
      <p align="center"><b>Booking.</b> Your link, your event types, your hours.</p>
    </td>
  </tr>
  <tr>
    <td width="50%">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="docs/images/dark-palette.png">
        <source media="(prefers-color-scheme: light)" srcset="docs/images/light-palette.png">
        <img src="docs/images/dark-palette.png" alt="The command palette over an open thread, with Reply, Archive and Move to folder.">
      </picture>
      <p align="center"><b>Command palette.</b> Every action, one key away.</p>
    </td>
    <td width="50%">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="docs/images/dark-settings.png">
        <source media="(prefers-color-scheme: light)" srcset="docs/images/light-settings.png">
        <img src="docs/images/dark-settings.png" alt="Appearance settings: mode, layout, motion and the themes.">
      </picture>
      <p align="center"><b>Appearance.</b> Your desktop's colors or one of 10 themes, in three layouts.</p>
    </td>
  </tr>
</table>

The screenshots use the demo accounts (`--demo`) and switch with your GitHub theme. They are rendered from the running app by [`crates/app/tests/capture/Readme.qml`](crates/app/tests/capture/Readme.qml).

## Accounts

| Provider | Sign-in | Mail | Calendar |
| --- | --- | --- | --- |
| Gmail and Google Workspace | Google sign-in or app password | IMAP, SMTP | Google Calendar |
| Outlook.com and Microsoft 365 | Microsoft sign-in | IMAP, SMTP or Microsoft Graph | Microsoft Graph |
| Fastmail | Fastmail sign-in or app password | IMAP, SMTP | CalDAV |
| iCloud | App password | IMAP, SMTP | CalDAV |
| Yahoo, AOL, Zoho, GMX, WEB.DE, Yandex | App password | IMAP, SMTP | CalDAV |
| Proton Mail | [Proton Mail Bridge](https://proton.me/mail/bridge) password | IMAP, SMTP through Bridge | — |
| Any other server | Password | IMAP, SMTP, found from your address | CalDAV, when the server publishes it |

Type your address, and Hyperbox finds the servers. For a custom domain, it reads the domain's mail records.

## Usage data

Hyperbox sends anonymous usage data, so its developer can see which features people use and what breaks. It never sends your mail. Turn it off in **Settings › General › Send anonymous usage data**; the first start tells you where the switch is. Set `DO_NOT_TRACK=1` or `HYPERBOX_NO_ANALYTICS=1` in your environment, and Hyperbox sends nothing at all.

What it sends:
- the app version and your system: Linux or macOS, its version and architecture, the desktop, the screen scale and the GPU maker;
- a random install ID, linked to no account (turn the switch off and on, and you get a new one);
- your country (the server reads it, then drops your IP address);
- the type of each account you add (Gmail, Microsoft, IMAP), never its address or domain;
- which features you use, as counts per day;
- the start time, sync times, crashes, hangs and error types, never error text. A crash, a hang or a panic goes with its stack: the code addresses of the functions that ran, the libraries that hold them (file name and build ID), the names of library functions and the last events before it, never memory contents. An error goes with its place in Hyperbox's code.

It never sends an address, a name, a subject, mail text, search words, a folder name, a calendar event, a file name or a URL. Every event is a typed value in the code, so the app cannot send anything else, and the usage data server drops any field it does not know. The events wait in a queue and go in small batches, one or two requests on a normal day. Debug builds and `--demo` send nothing. The full list is in [ADR 0026](docs/adr/0026-usage-analytics.md).

## Install

Hyperbox runs on Linux (x86_64) and on macOS (Apple silicon). Install it for your user with one line:

```sh
curl -fsSL https://hyperbox.email/install.sh | sh
```

On Linux it downloads the AppImage of the latest release, checks it against the release's `SHA256SUMS`, adds Hyperbox to your launcher, and tells you each step your system needs (FUSE, the AppArmor profile on Ubuntu 23.10 and later, your `PATH`). On a Mac it downloads the DMG, checks it, and copies Hyperbox to Applications. The app then updates itself. Run it again to repair; `sh -s -- --uninstall` removes it.

- **Arch Linux** and Arch-based systems: `yay -S hyperbox-bin` (AUR); pacman updates it.
- **By hand:** the AppImage or the DMG from the [releases page](https://github.com/daedlock/hyperbox/releases). Make the AppImage executable and start it once; it adds itself to your launcher. Drag the DMG's Hyperbox to Applications.
- **The first open on a Mac:** Hyperbox is signed, but not notarized by Apple. The one-line installer opens it with no prompt. A DMG from the browser gets the download quarantine: at the first open macOS says it cannot verify Hyperbox. Click **Done**, open **System Settings › Privacy & Security**, click **Open Anyway**, and open Hyperbox again. This happens once; its updates do not ask again.
- **Tiling window managers** (Sway, Hyprland, i3): start a Secret Service keyring (gnome-keyring or KeePassXC) before you add an account.

The steps for each system are in [docs/install.md](docs/install.md). A Windows package is planned ([ADR 0017](docs/adr/0017-distribution-and-updates.md)).

## Build from source

### 1. Install the dependencies

You need Rust 1.89 or later, Qt 6 with Qt Quick, Qt Multimedia (it plays attachments), and clang. On Arch Linux:

```sh
sudo pacman -S --needed base-devel git clang rustup sqlite \
    qt6-base qt6-declarative qt6-shadertools qt6-svg qt6-multimedia
rustup default stable
```

On other systems, install the same Qt 6 modules from your package manager. Optional: the `libebook-1.2` development files let Hyperbox show photos from your Evolution address books.

The build uses [sccache](https://github.com/mozilla/sccache) to share compiled crates between builds. Install it with `cargo install sccache --locked`, or build without it: `export CARGO_BUILD_RUSTC_WRAPPER=""`.

### 2. Build and run

```sh
git clone https://github.com/daedlock/hyperbox.git
cd hyperbox
cargo run --release -- --demo     # try it with demo accounts first
cargo run --release               # then with your own mail
```

`--demo` shows demo accounts and never touches your real data. The first build compiles Qt bindings and takes several minutes.

### 3. Install for your user

To start Hyperbox from your launcher and get notifications and the tray icon, install the binary, the desktop entry, the D-Bus service and the icons as [docs/install.md](docs/install.md#install-a-source-build-for-your-user) shows.

### Develop beside an installed Hyperbox

A debug build (`cargo run`, `tools/hb.py run`) is the **Devel profile**: a separate app that runs at the same time as an installed Hyperbox and never reads or changes its data.

| | Release build | Debug build (Devel profile) |
| --- | --- | --- |
| App ID, D-Bus name, Wayland app ID | `email.hyperbox.Hyperbox` | `email.hyperbox.Hyperbox.Devel` |
| Home folder: settings, mail, caches, client files | `~/.hyperbox` | `~/.hyperbox-devel` |
| Keyring items | `application=hyperbox` | `application=hyperbox-devel` |

Each profile keeps every file in its home folder, on every platform (`%USERPROFILE%\.hyperbox` on Windows):

```
~/.hyperbox/
├── settings.conf       the app's settings (INI)
├── google.env          optional OAuth clients (mode 600)
├── microsoft.env
├── material.json       optional Material palette (matugen)
├── mail.sqlite         the mail store, with its -wal and -shm files
├── queue.sqlite        changes that wait for the server
├── booking.json
├── spelling-words.txt  words added with "Add to dictionary", one per line
├── attachments/        downloaded attachments
├── cache/avatars/      sender photos
├── opened/             files opened in another app, cleared at each start
└── launcher.sock       the running app's launch socket
```

Only the keyring items and the desktop's launcher files (the desktop entry, the D-Bus service and the icons in `~/.local/share`) are outside it. A build from before 2026-11-30 kept the files in `~/.local/share/Hyperbox`, `~/.config/Hyperbox` and `~/.config/hyperbox`; Hyperbox does not move them. `HYPERBOX_HOME=<folder>` (an absolute path) names another home folder.

Set `HYPERBOX_PROFILE` in `.env` (or in the build environment) to choose another profile: a name (letters, digits, `_`) such as `HYPERBOX_PROFILE=Test2` gives a second separate copy, and `HYPERBOX_PROFILE=release` makes any build the release app. Rebuild after a change. Each profile has its own OAuth client files and Material palette. A dev profile installs its own launcher files at each start (the desktop entry "Hyperbox (Devel)", its D-Bus service file and the dev icon: the app icon with a "DEV" pill, `crates/desktop/data/icons/dev/`), so the launcher and the taskbar tell it from the release app; the entry runs the build that started last. Its window shows a "DEV" badge at the foot of the app rail. Notifications and the tray still show the release app's icon. `HYPERBOX_DATA_DIR=<folder>` still points any profile at another data folder (for example, a copy of real mail).

### Sign-in clients for source builds

Google and Microsoft sign-in need an OAuth client. The release packages have one built in. For a source build, copy `.env.example` to `.env` and fill in your own client: the build reads it, and `tools/slot.py` copies it to each build slot. Rebuild after a change. Hyperbox also reads the same names from the environment, or from a private file (mode 600) in the profile's home folder (`~/.hyperbox/`, or `~/.hyperbox-devel/` for a debug build), at run time; these come before the built-in client:

| Provider | File | Keys |
| --- | --- | --- |
| Google | `google.env` | `HYPERBOX_GOOGLE_CLIENT_ID`, `HYPERBOX_GOOGLE_CLIENT_SECRET` |
| Microsoft | `microsoft.env` | `HYPERBOX_MICROSOFT_CLIENT_ID` |

Make a "Desktop app" client in your own Google Cloud project (enable the Gmail API and the Google Calendar API), or a public client in Microsoft Entra. Accounts with an app password need no client.

## Keyboard

Press <kbd>?</kbd> in the app to see every shortcut.

| Navigate | | Act | | Write | |
| --- | --- | --- | --- | --- | --- |
| Next / previous | <kbd>J</kbd> <kbd>K</kbd> | Archive | <kbd>E</kbd> | Compose | <kbd>C</kbd> |
| Open / back | <kbd>Enter</kbd> <kbd>Esc</kbd> | Move to folder | <kbd>V</kbd> | Reply | <kbd>R</kbd> |
| Search | <kbd>/</kbd> | Star | <kbd>S</kbd> | Reply all | <kbd>Shift</kbd> <kbd>R</kbd> |
| Command palette | <kbd>Ctrl</kbd> <kbd>K</kbd> | Read or unread | <kbd>U</kbd> | Forward | <kbd>F</kbd> |
| Go to account 1–9 | <kbd>G</kbd> <kbd>1</kbd>–<kbd>9</kbd> | Delete | <kbd>#</kbd> | Send | <kbd>Ctrl</kbd> <kbd>Enter</kbd> |
| Mail / calendar | <kbd>G</kbd> <kbd>M</kbd> · <kbd>G</kbd> <kbd>C</kbd> | Undo | <kbd>Z</kbd> | Settings | <kbd>Ctrl</kbd> <kbd>,</kbd> |

## Architecture

```mermaid
flowchart LR
    UI["QML UI<br/><sub>Hyperbox.Ui kit · screens</sub>"] <-->|cxx-qt bridge| APP["App<br/><sub>Rust</sub>"]
    APP --> STORE[("Local store<br/><sub>SQLite · FTS5</sub>")]
    APP --> SYNC["Sync engine<br/><sub>queue · retry · cursors</sub>"]
    SYNC --> STORE
    SYNC --> B["Backends<br/><sub>IMAP · SMTP · Gmail · Graph · CalDAV</sub>"]
    B --> NET["Providers' servers"]
```

- **The UI reads only the local store.** The sync engine brings server changes into the store and sends queued actions out, with retry and backoff. A backend never sleeps, retries or stores: the engine owns every policy.
- **Rust core, thin bridge.** The mail core, the store, sync and every protocol are plain Rust crates with no Qt. A thin [cxx-qt](https://github.com/KDAB/cxx-qt) bridge connects them to QML.
- **Every frame on time.** Qt Quick renders on the GPU through RHI with the threaded render loop. Blocking work never runs on the GUI thread.
- **HTML mail drawn by the app.** A small HTML and CSS engine ([litehtml](https://github.com/litehtml/litehtml)) lays out each mail, and Qt Quick draws it: no browser, no script, no process per message ([ADR 0022](docs/adr/0022-mail-pages-drawn-by-the-app.md)).

The decisions behind the design are in [`docs/adr/`](docs/adr/), and the crate map is in [CONTRIBUTING.md](CONTRIBUTING.md#the-repository).

## Documentation

| Document | Content |
| --- | --- |
| [User guide](docs/guide.md) | Google Calendar, sender photos, notifications, the system theme. |
| [Install](docs/install.md) | The installer, the AUR package, the AppImage, the keyring, and a source install. |
| [Release](docs/release.md) | How a release (Linux and macOS) is built and published: the secrets, the tag, the AUR. |
| [Report a bug](docs/bug-report.md) | What to put in a bug report, where the log and crash files are, and what to remove first. |
| [Security](SECURITY.md) | How to report a vulnerability in private, and what is in scope. |
| [Contributing](CONTRIBUTING.md) | The crates, the dev tools, and the rules for a good change. |
| [Decisions](docs/adr/) | Architecture decision records. |
| [Glossary](CONTEXT.md) | The words Hyperbox uses in code and UI. |

## How Hyperbox is made

Hyperbox is made by one developer with Claude Code agents, and most of the code is written by the agents: 326 of the 348 commits name Claude as co-author. The agents work from written rules ([CLAUDE.md](CLAUDE.md)), the decisions in [`docs/adr/`](docs/adr/), and typed contracts between the crates. Changes go through pull requests that list the checks that ran: the crate tests, the QML tests, and captures of the running app. Each design starts as an artboard that the developer approves before it is built.

## Community

Ask a question, share an idea or talk with other people who use Hyperbox on [Discord](https://discord.gg/SWndJDP7tn).

## Contributing

Bug reports, ideas and pull requests are welcome. For a bug, [docs/bug-report.md](docs/bug-report.md) tells you where the log and crash files are. For a change, read [CONTRIBUTING.md](CONTRIBUTING.md) first: it explains how to build fast, how to test QML without a build, and what we check in a review.

## License

Hyperbox is free software under the [GNU General Public License v3.0 or later](LICENSE).

The interface uses [Geist and Geist Mono](https://github.com/vercel/geist-font), and the logo uses [Space Grotesk](https://github.com/floriankarsten/space-grotesk), all under the SIL Open Font License 1.1. Company logos are [provided by Logo.dev](https://www.logo.dev).

<br>

<p align="center">
  <img src="crates/desktop/data/icons/hicolor/64x64/apps/email.hyperbox.Hyperbox.png" width="32" height="32" alt="">
</p>
