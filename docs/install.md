# Install

Hyperbox runs on Linux (x86_64; aarch64 later). Each release is on the [releases page](https://github.com/daedlock/hyperbox/releases), with a `SHA256SUMS` file. The channels are in [ADR 0017](adr/0017-distribution-and-updates.md).

## One line (all systems)

```sh
curl -fsSL https://hyperbox.email/install.sh | sh
```

The installer (`packaging/install.sh`, attached to each release; `hyperbox.email/install.sh` sends you to the latest one) does these steps for your user. It never uses `sudo` without asking you, and does not run as root.

1. It finds your system and architecture. It stops with a clear message on aarch64 and macOS (not out yet) and on a system without glibc 2.35 (Ubuntu 22.04, Debian 12, Fedora 36 and later have it).
2. It downloads `Hyperbox-linux-x86_64.AppImage` and `SHA256SUMS` from the release, and stops if the checksum is wrong. A file that is installed and correct is not downloaded again.
3. It installs the AppImage as `~/.local/share/hyperbox/Hyperbox.AppImage` (a folder you can write to, so the app updates itself there) and links `~/.local/bin/hyperbox` to it.
4. It runs `Hyperbox.AppImage --register`, which writes the desktop entry, the D-Bus service file and the icons and exits, so Hyperbox is in your launcher before the first start. (The AppImages of 0.1.0 and 0.1.1 do not have `--register`; with them, the first start does this.)
5. It checks what the AppImage needs from the system: FUSE (it shows the package for apt, dnf, zypper or pacman), the libraries (like `ldd`), and on Ubuntu 23.10 and later the AppArmor profile for the mail reader's sandbox. It shows the profile command and asks before it runs it with `sudo`; without a terminal, it only shows it.
6. It tells you when `gapplication` (GLib) is missing: the launcher entry uses it to open a running Hyperbox at once (a few ms); without it, a launch starts the AppImage, which hands over to the running Hyperbox (seconds). Debian and Ubuntu: `libglib2.0-bin`; Fedora and Arch: `glib2`; openSUSE: `glib2-tools`.
7. On Arch Linux, it shows the AUR package first. It tells you how to put `~/.local/bin` on your `PATH` (bash, zsh, fish) when it is not there.

Options (after `sh -s --`):

| Option | What |
| --- | --- |
| `--version X.Y.Z` (or `HYPERBOX_VERSION=X.Y.Z`) | Install that release, not the latest. The app then updates itself to the latest. |
| `--uninstall` | Remove the AppImage, the link, and the launcher entry, D-Bus service file, icons and start-at-login entry that this AppImage wrote; it also removes waiting updates and asks before it removes the AppArmor profile. Your mail, settings and secrets stay; it shows where they are. |
| `--help` | The options. |

Environment variables (all optional):

| Variable | What |
| --- | --- |
| `HYPERBOX_VERSION=X.Y.Z` | The same as `--version`. |
| `HYPERBOX_RELEASE_BASE_URL` | A mirror of `https://github.com/daedlock/hyperbox/releases` with the same layout: `latest/download/<file>` and `download/vX.Y.Z/<file>`, each folder with its `SHA256SUMS`. A local folder works as `file:///path` (curl). |
| `HYPERBOX_INSTALL_DIR` | The AppImage's folder (default `~/.local/share/hyperbox`). It must be a folder you can write to, or the app cannot update itself. |
| `HYPERBOX_BIN_DIR` | Where the `hyperbox` link goes (default `~/.local/bin`). |
| `NO_COLOR=1` | No colors and no animation. |

A relative folder is taken from the current folder, and trailing slashes are removed. Give `--uninstall` the same `HYPERBOX_INSTALL_DIR` and `HYPERBOX_BIN_DIR`, for example:

```sh
curl -fsSL https://hyperbox.email/install.sh | HYPERBOX_INSTALL_DIR=~/Applications/hyperbox sh
```

Run the installer again to update or repair an install. For example, to remove Hyperbox:

```sh
curl -fsSL https://hyperbox.email/install.sh | sh -s -- --uninstall
```

The other ways:

| System | Package |
| --- | --- |
| Arch Linux and Arch-based (Manjaro, EndeavourOS, CachyOS) | AUR: `hyperbox-bin` |
| Ubuntu 22.04 and later, Debian 12 and later, Fedora, openSUSE, others | AppImage, by hand |

## Arch Linux (AUR)

```sh
yay -S hyperbox-bin        # or: paru -S hyperbox-bin
```

The package holds the same files as the AppImage, with their own Qt and Qt WebEngine, in `/opt/hyperbox`, and installs the desktop entry, the D-Bus service file and the icons. pacman updates it; the app does not update itself.

## AppImage by hand (Ubuntu, Debian, Fedora and others)

1. Download `Hyperbox-linux-x86_64.AppImage` from the [releases page](https://github.com/daedlock/hyperbox/releases).
2. Put it in a folder that stays, for example `~/Applications`, and make it executable:

   ```sh
   mkdir -p ~/Applications && mv ~/Downloads/Hyperbox-linux-x86_64.AppImage ~/Applications/
   chmod +x ~/Applications/Hyperbox-linux-x86_64.AppImage
   ```

3. Start it once: `~/Applications/Hyperbox-linux-x86_64.AppImage`. The first start adds Hyperbox to your launcher: it writes the desktop entry, the D-Bus service file and the icons in `~/.local/share` with the AppImage's path. When you move the AppImage, start it once from its new place.

The AppImage brings its own Qt and Qt WebEngine. It needs FUSE to mount itself: Ubuntu 22.04 and later have it. If it does not start and says FUSE is missing, install `fuse3` (Ubuntu and Debian: `sudo apt install fuse3`; Fedora: `sudo dnf install fuse3`). It does not need `libfuse2`.

### Updates

The AppImage updates itself. It looks for a new version at start and every 6 hours (one request to the releases of `daedlock/hyperbox`), downloads it in the background, and replaces the AppImage file when Hyperbox quits. If Hyperbox did not quit (for example, you logged out), the next start puts the new version in place first. The file keeps its name and its folder, so the launcher entry and the AppArmor profile stay right. If the AppImage is in a folder that you cannot write to, the update asks for your password (`pkexec`). Downloads wait in `/var/tmp/velopack/Hyperbox`.

### Ubuntu 23.10 and later: allow the mail reader's sandbox once

Hyperbox shows HTML mail in a sandbox (Chromium's, in Qt WebEngine), and the sandbox needs user namespaces. Ubuntu 23.10 and later (and distributions based on them) let a program use them only with an AppArmor profile. Hyperbox never turns the sandbox off. If your system blocks it, Hyperbox shows a notification and stops at start. Install its AppArmor profile once:

```sh
app=~/Applications/Hyperbox-linux-x86_64.AppImage
"$app" --apparmor-profile | sudo tee /etc/apparmor.d/hyperbox >/dev/null
sudo apparmor_parser -r /etc/apparmor.d/hyperbox
```

The profile names the AppImage's path. It lets that file, and the processes it starts, make user namespaces, and it adds no other rule (`flags=(unconfined)`, as Ubuntu's profiles for Chromium-based browsers do). Do it again when you move the AppImage or rename it; an update keeps the path. To remove it: `sudo apparmor_parser -R /etc/apparmor.d/hyperbox && sudo rm /etc/apparmor.d/hyperbox`.

Do not use `--no-sandbox` or turn off `kernel.apparmor_restrict_unprivileged_userns`: Hyperbox shows mail from strangers.

### Remove the AppImage

```sh
rm ~/Applications/Hyperbox-linux-x86_64.AppImage
rm -rf /var/tmp/velopack/Hyperbox
rm ~/.local/share/applications/email.hyperbox.Hyperbox.desktop ~/.local/share/dbus-1/services/email.hyperbox.Hyperbox.service
```

Your mail data stays in `~/.local/share/Hyperbox`.

## Keyring (all systems)

Hyperbox keeps account passwords and sign-in tokens in the Secret Service keyring. GNOME and KDE Plasma start one. On a tiling window manager (Sway, Hyprland, i3, niri) or another desktop without one, install and start a keyring before you add an account:

- `gnome-keyring`: start it with your session, for example `exec gnome-keyring-daemon --start --components=secrets` in your compositor's config, or through PAM (see your distribution's wiki);
- or KeePassXC with "Secret Service integration" on.

The tray icon needs a StatusNotifierItem tray (Waybar's `tray` module, KDE, GNOME with the AppIndicator extension). Notifications need a notification service (mako, dunst, swaync, the desktop's own).

## Install a source build for your user

Run these lines from the project root after `cargo build --release -p hyperbox`. They install the binary, the desktop entry, the D-Bus service file and the icons:

```sh
bin_dir="$HOME/.local/bin"
data_dir="${XDG_DATA_HOME:-$HOME/.local/share}"
install -Dm755 target/release/hyperbox "$bin_dir/hyperbox"
install -Dm644 crates/desktop/data/email.hyperbox.Hyperbox.desktop "$data_dir/applications/email.hyperbox.Hyperbox.desktop"
sed "s|/usr/bin/hyperbox|$bin_dir/hyperbox|" crates/desktop/data/email.hyperbox.Hyperbox.service | install -Dm644 /dev/stdin "$data_dir/dbus-1/services/email.hyperbox.Hyperbox.service"
mkdir -p "$data_dir/icons" && cp -r crates/desktop/data/icons/hicolor "$data_dir/icons/"
```

`$bin_dir` must be on your desktop session's `PATH` for launchers that run `Exec=hyperbox`. An AppImage does not replace this desktop entry: remove it first if you change to the AppImage.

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
