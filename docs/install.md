# Install

Hyperbox has no packages yet. Build it from source as the [README](../README.md#build-from-source) shows, then install it for your user with the steps below. The planned packages (AUR, AppImage, Windows, macOS) are in [ADR 0017](adr/0017-distribution-and-updates.md).

## Install for your user

Run these lines from the project root after `cargo build --release -p hyperbox`. They install the binary, the desktop entry, the D-Bus service file and the icons:

```sh
bin_dir="$HOME/.local/bin"
data_dir="${XDG_DATA_HOME:-$HOME/.local/share}"
install -Dm755 target/release/hyperbox "$bin_dir/hyperbox"
install -Dm644 crates/desktop/data/email.hyperbox.Hyperbox.desktop "$data_dir/applications/email.hyperbox.Hyperbox.desktop"
sed "s|/usr/bin/hyperbox|$bin_dir/hyperbox|" crates/desktop/data/email.hyperbox.Hyperbox.service | install -Dm644 /dev/stdin "$data_dir/dbus-1/services/email.hyperbox.Hyperbox.service"
mkdir -p "$data_dir/icons" && cp -r crates/desktop/data/icons/hicolor "$data_dir/icons/"
```

`$bin_dir` must be on your desktop session's `PATH` for launchers that run `Exec=hyperbox`.

The icons are the app icon at 16 to 512 px and as an SVG (`scalable`), and the tray glyphs (`symbolic`). They replace the icons of an earlier install.

### Why each file

- **The desktop entry** is `DBusActivatable`. A launcher or dock reaches a running Hyperbox over D-Bus and opens its window at once. When Hyperbox does not run, the bus starts it ([ADR 0009](adr/0009-background-process-and-launcher.md)).
- **The portal** uses the desktop entry to identify Hyperbox for notifications, the background permission and start at login.
- **The tray icon** is the one-color glyph: a box with paper inside while new mail waits, an empty box when the inbox is clear. The desktop gives the installed symbolic icon its panel's text color. Without the installed icons, the glyph is white on a dark desktop and black on a light one.

Closing the window keeps Hyperbox running with its tray icon. Quit from the tray menu or with <kbd>Ctrl</kbd>+<kbd>Q</kbd>.

## Upgrading from Hushbox

Hyperbox was named Hushbox until 2026-11-28. The first start of Hyperbox moves what Hushbox left, before it opens mail or reads a secret (`crates/app/src/rename.rs`, `crates/app/src/keyring.rs`):

- the mail data `$XDG_DATA_HOME/Hushbox` to `Hyperbox`, the settings `$XDG_CONFIG_HOME/Hushbox/Hushbox.conf` to `Hyperbox/Hyperbox.conf`, the OAuth client files `$XDG_CONFIG_HOME/hushbox/` to `hyperbox/` (their mode stays 600), and the cache `$XDG_CACHE_HOME/Hushbox` to `Hyperbox`;
- the keyring secrets (`application=hushbox`) to `application=hyperbox`: each secret is copied and read back before the old item is removed;
- the start-at-login entry that the portal made for the old app ID `dev.hushbox.Hushbox`: it is removed, and the app asks for the new one if start at login is on;
- the desktop entry, D-Bus service file and icons of `dev.hushbox.Hushbox` in the data home, once the desktop entry of `email.hyperbox.Hyperbox` is installed there.

Nothing moves while Hushbox still runs: quit Hushbox (tray menu → Quit) first. A step that fails keeps the old place in use, and the next start tries again. Until the next release, the old names also still work for the environment variables (`HUSHBOX_…`), the client files and their keys, and a matugen palette in `$XDG_CONFIG_HOME/Hushbox/material.json`.

Install the new files as shown above before the first start, so that start removes the old ones. The old binary stays: remove it yourself with `rm -f "$HOME/.local/bin/hushbox"`.
