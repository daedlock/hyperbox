<img src="crates/desktop/data/icons/hicolor/scalable/apps/email.hyperbox.Hyperbox.svg" width="96" height="96" alt="">

# Hyperbox

A local-first email client for Linux. Qt Quick (QML) UI, Rust core.

Hyperbox was named Hushbox until 2026-11-28. The git history, the GitHub repository (`daedlock/hushbox`) and the booking service's D1 database (`hushbox-booking`) still have the old name. See [Upgrading from Hushbox](#upgrading-from-hushbox).

The domain is `hyperbox.email`, and the app ID is its reverse, `email.hyperbox.Hyperbox` (owner, 2026-11-28). The domain is set in two places only: `HYPERBOX_DOMAIN` in `.cargo/config.toml` for the app (an environment variable of the same name overrides it at build time), and the `vars` in `services/booking/wrangler.jsonc` (`PUBLIC_URL`, `MAIL_FROM`, `SITE_URL`) for the booking service. The DNS, the routes and the mail aliases of the domain are in [`docs/domain.md`](docs/domain.md).

| Path | Content |
| --- | --- |
| `CONTEXT.md` | Domain glossary. Use these words in code and UI. |
| `crates/avatars/` | `hyperbox-avatars` resolves sender photos and stores thumbnails for offline use. It has no Qt dependency. |
| `crates/core/` | `hyperbox-core`: the mail core. No Qt. |
| `crates/tokens/` | `hyperbox-tokens`: reads `tokens.json`, OKLCH to sRGB, writes `Theme.qml` and `Icons.qml` into `crates/ui/qml/foundation/`. At run time: the System palette engine and the color audit (`docs/adr/0005`). |
| `crates/desktop/` | `hyperbox-desktop`: reads the desktop's appearance (XDG portal, `kdeglobals`, a matugen palette file). No Qt. `matugen/` has the template. |
| `crates/ui/` | `hyperbox-ui`: the QML module `Hyperbox.Ui`, the kit that screens are built from. See `crates/ui/README.md`. |
| `crates/booking/` | `hyperbox-booking`: the client of the booking service's Desktop API (`services/booking/API.md`), the local copy of event types and bookings with its queue of edits, and an in-memory demo service. No Qt. |
| `crates/app/` | `hyperbox`: the QML app, the cxx-qt bridge, and the dev tools `hyperbox-capture` and `hyperbox-bench`. See `docs/adr/0001-workspace-layout.md`. |
| `tools/` | Dev tools: `hb.py` (build, check, QML tests), `slot.py` (build slots), `disk_clean.py`, `bench.py` (frame times). |
| `tasks/` | Live work is in the [private Hyperbox project](https://github.com/users/daedlock/projects/4). See [task instructions](tasks/README.md) for agent access and archived notes. |
| `CLAUDE.md` | Instructions that Claude Code reads at the start of each session. |
| Design | Not in this repo: the Hyperbox UI design system, the Hyperbox Screens artboards and the Hyperbox Brand book are claude.ai artifacts (links in `CLAUDE.md`). The landing page is the `daedlock/hushbox-site` repo. |
| `docs/adr/` | Decisions that are hard to change. |

## Google Calendar

Run `cargo run`, open **Calendar** in the sidebar, and select your Gmail or Google Workspace account. Click **Connect** next to its address and approve read-only calendar access in your browser. This also works when the account uses a Gmail IMAP app password. Each account has its own calendar permission.

Choose **Day**, **Week** or **Month** to see your primary and shared calendars. Click an event to see guests and join a meeting. Click or drag an empty time slot in Day or Week to create an event. Add guests by email and select **Add Google Meet** if needed. Open an event you organize and choose **Edit** to change its details or guest list.

The first save asks for Google permission to write events. Saving guest changes sends invitation updates through Google. Open a new date range or choose **Refresh calendars** to fetch changes. You can read previously fetched dates offline. Saving changes currently requires a connection.

Choose **Does not repeat** in the new-event card to set a repeat schedule. For a custom schedule, choose the interval and when it ends. To act on an existing event, open its card, right-click it, or focus it and press **Shift+F10**. Invited guests can answer Yes, Maybe or No. Organizers can delete one occurrence, this and following occurrences, or the whole series. Removing an invitation from your own calendar is a separate action. For a future-only response on an open-ended invitation that has already started, use **Open in Google Calendar**. Hyperbox can apply the response directly to a finite invitation with up to 730 outstanding changes.

For a development build, enable **Google Calendar API** in the Google Cloud project that owns the Hyperbox desktop OAuth client. The app uses the same desktop client configuration as Gmail sign-in. If the OAuth app is in Testing, use an account listed under its test users. [Google Calendar API setup](https://developers.google.com/workspace/calendar/api/quickstart/python#enable_the_api)

## Sender photos

The thread list and message headers share one avatar cache in the mail profile at `cache/avatars/avatars.sqlite3`. Hyperbox checks the sender's address against local Evolution address books. Building with the `libebook-1.2` development files enables that source on Linux. Initials appear while a lookup runs or when no photo is available.

In **Settings → Accounts**, turn on **Company logos** to look up company domains or **Gravatar photos** to look up a hash of the sender's address. Both switches start off. Builds read `HYPERBOX_LOGO_DEV_TOKEN` from the project-root `.env` file (or the build environment in CI). Only the Logo.dev publishable key (`pk_…`) is included in the executable. Users can enable company logos without setting up a key. [Logos provided by Logo.dev](https://www.logo.dev).

## Desktop notifications

Hyperbox sends new-mail alerts to the Linux notification service. The desktop controls their appearance, sound and Do Not Disturb. Use **Settings → Notifications** to change which accounts can send alerts.

For an unpackaged installation, install the binary, the desktop entry, the D-Bus service file and the icons. The desktop entry is `DBusActivatable`: a launcher or dock reaches a running Hyperbox over D-Bus and opens its window at once; when Hyperbox does not run, the bus starts it. The portal also uses the desktop entry to identify Hyperbox for notifications, the background permission and start at login. Closing the window keeps Hyperbox running with its tray icon; quit from the tray menu or with Ctrl+Q. The tray icon is the one-color glyph: a box with paper inside while new mail waits, an empty box when the inbox is clear. The desktop gives the installed symbolic icon its panel's text color; without the installed icons, the glyph is white on a dark desktop and black on a light one. Run from the project root after `cargo build --release -p hyperbox`.

```sh
bin_dir="$HOME/.local/bin"
data_dir="${XDG_DATA_HOME:-$HOME/.local/share}"
install -Dm755 target/release/hyperbox "$bin_dir/hyperbox"
install -Dm644 crates/desktop/data/email.hyperbox.Hyperbox.desktop "$data_dir/applications/email.hyperbox.Hyperbox.desktop"
sed "s|/usr/bin/hyperbox|$bin_dir/hyperbox|" crates/desktop/data/email.hyperbox.Hyperbox.service | install -Dm644 /dev/stdin "$data_dir/dbus-1/services/email.hyperbox.Hyperbox.service"
mkdir -p "$data_dir/icons" && cp -r crates/desktop/data/icons/hicolor "$data_dir/icons/"
```

The icons are the app icon at 16 to 512 px and as an SVG (`scalable`), and the tray glyphs (`symbolic`). They replace the icons of an earlier install.

`$bin_dir` must be on your desktop session's `PATH` for launchers that run `Exec=hyperbox`.

## Upgrading from Hushbox

The first start of Hyperbox moves what Hushbox left, before it opens mail or reads a secret (`crates/app/src/rename.rs`, `crates/app/src/keyring.rs`):

- the mail data `$XDG_DATA_HOME/Hushbox` to `Hyperbox`, the settings `$XDG_CONFIG_HOME/Hushbox/Hushbox.conf` to `Hyperbox/Hyperbox.conf`, the OAuth client files `$XDG_CONFIG_HOME/hushbox/` to `hyperbox/` (their mode stays 600), and the cache `$XDG_CACHE_HOME/Hushbox` to `Hyperbox`;
- the keyring secrets (`application=hushbox`) to `application=hyperbox`: each secret is copied and read back before the old item is removed;
- the start-at-login entry that the portal made for the old app ID `dev.hushbox.Hushbox`: it is removed, and the app asks for the new one if start at login is on;
- the desktop entry, D-Bus service file and icons of `dev.hushbox.Hushbox` in the data home, once the desktop entry of `email.hyperbox.Hyperbox` is installed there.

Nothing moves while Hushbox still runs: quit Hushbox (tray menu → Quit) first. A step that fails keeps the old place in use, and the next start tries again. Until the next release, the old names also still work for the environment variables (`HUSHBOX_…`), the client files and their keys, and a matugen palette in `$XDG_CONFIG_HOME/Hushbox/material.json`.

Install the new files as shown above before the first start, so that start removes the old ones. The old binary stays: remove it yourself with `rm -f "$HOME/.local/bin/hushbox"`.
