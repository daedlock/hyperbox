# Install

Hyperbox runs on Linux (x86_64; aarch64 later) and on macOS (Apple silicon, macOS 15 and later; Intel Macs later). Each release is on the [releases page](https://github.com/daedlock/hyperbox/releases), with a `SHA256SUMS` file. The channels are in [ADR 0017](adr/0017-distribution-and-updates.md).

## One line (all systems)

```sh
curl -fsSL https://hyperbox.email/install.sh | sh
```

The installer (`packaging/install.sh`, attached to each release; `hyperbox.email/install.sh` sends you to the latest one) does these steps for your user. It never uses `sudo` without asking you, and does not run as root.

1. It finds your system and architecture. On a Mac it installs the DMG's app (see **macOS**). It stops with a clear message on aarch64 Linux and Intel Macs (not out yet) and on a system without glibc 2.35 (Ubuntu 22.04, Debian 12, Fedora 36 and later have it).
2. It downloads `SHA256SUMS` and the release's AppImage (`Hyperbox-X.Y.Z-linux-x86_64.AppImage`: each release file names its version, and the installer shows it), and stops if the checksum is wrong. A file that is installed and correct is not downloaded again.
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
| `HYPERBOX_INSTALL_DIR` | The AppImage's folder (default `~/.local/share/hyperbox`). It must be a folder you can write to, or the app cannot update itself. On macOS: the folder of `Hyperbox.app` (default `/Applications`, or `~/Applications` when `/Applications` is not yours). |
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

1. Download `Hyperbox-X.Y.Z-linux-x86_64.AppImage` from the [releases page](https://github.com/daedlock/hyperbox/releases). The file name gives the version.
2. Put it in a folder that stays, for example `~/Applications`, as `Hyperbox.AppImage`, and make it executable. The app updates this file in place and keeps its name, so a name with a version would soon be wrong:

   ```sh
   mkdir -p ~/Applications && mv ~/Downloads/Hyperbox-*-linux-x86_64.AppImage ~/Applications/Hyperbox.AppImage
   chmod +x ~/Applications/Hyperbox.AppImage
   ```

3. Start it once: `~/Applications/Hyperbox.AppImage`. The first start adds Hyperbox to your launcher: it writes the desktop entry, the D-Bus service file and the icons in `~/.local/share` with the AppImage's path. When you move the AppImage, start it once from its new place.

The AppImage brings its own Qt and Qt WebEngine. It needs FUSE to mount itself: Ubuntu 22.04 and later have it. If it does not start and says FUSE is missing, install `fuse3` (Ubuntu and Debian: `sudo apt install fuse3`; Fedora: `sudo dnf install fuse3`). It does not need `libfuse2`.

### Updates

The AppImage updates itself. It looks for a new version at start and every 6 hours (one request to the releases of `daedlock/hyperbox`), downloads it in the background, and replaces the AppImage file when Hyperbox quits. If Hyperbox did not quit (for example, you logged out), the next start puts the new version in place first. The file keeps its name and its folder, so the launcher entry and the AppArmor profile stay right. If the AppImage is in a folder that you cannot write to, the update asks for your password (`pkexec`). Downloads wait in `/var/tmp/velopack/Hyperbox`.

### Ubuntu 23.10 and later: allow the mail reader's sandbox once

Hyperbox shows HTML mail in a sandbox (Chromium's, in Qt WebEngine), and the sandbox needs user namespaces. Ubuntu 23.10 and later (and distributions based on them) let a program use them only with an AppArmor profile. Hyperbox never turns the sandbox off. If your system blocks it, Hyperbox shows a notification and stops at start. Install its AppArmor profile once:

```sh
app=~/Applications/Hyperbox.AppImage
"$app" --apparmor-profile | sudo tee /etc/apparmor.d/hyperbox >/dev/null
sudo apparmor_parser -r /etc/apparmor.d/hyperbox
```

The profile names the AppImage's path. It lets that file, and the processes it starts, make user namespaces, and it adds no other rule (`flags=(unconfined)`, as Ubuntu's profiles for Chromium-based browsers do). Do it again when you move the AppImage or rename it; an update keeps the path. To remove it: `sudo apparmor_parser -R /etc/apparmor.d/hyperbox && sudo rm /etc/apparmor.d/hyperbox`.

Do not use `--no-sandbox` or turn off `kernel.apparmor_restrict_unprivileged_userns`: Hyperbox shows mail from strangers.

### Remove the AppImage

```sh
rm ~/Applications/Hyperbox.AppImage
rm -rf /var/tmp/velopack/Hyperbox
rm ~/.local/share/applications/email.hyperbox.Hyperbox.desktop ~/.local/share/dbus-1/services/email.hyperbox.Hyperbox.service
```

Your mail data and settings stay in `~/.hyperbox`.

## macOS

Hyperbox for macOS is a disk image, `Hyperbox-X.Y.Z-macos-arm64.dmg`, with `Hyperbox.app` inside. It brings its own Qt and Qt WebEngine. It needs an Apple silicon Mac with macOS 15 or later.

- **One line:** `curl -fsSL https://hyperbox.email/install.sh | sh` downloads the DMG, checks it against `SHA256SUMS`, copies `Hyperbox.app` to `/Applications` and links `~/.local/bin/hyperbox` to it. `sh -s -- --uninstall` removes both.
- **By hand:** open the DMG from the [releases page](https://github.com/daedlock/hyperbox/releases) and drag Hyperbox to Applications.

The first open: the current releases are not notarized by Apple (the Apple Developer Program is an open point in [ADR 0017](adr/0017-distribution-and-updates.md)), so macOS says it cannot verify the app. Open it once, then allow it in System Settings › Privacy & Security › Open Anyway, or right-click Hyperbox in the Applications folder and choose Open. This happens once; the app's own updates need no second allow.

What works as on Linux: the account secrets go in the login keychain (Keychain Access shows them under `email.hyperbox.Hyperbox`); notifications come through Notification Center (macOS asks you to allow them at the first start; the app's banners and sounds are in System Settings › Notifications › Hyperbox); the Unified Inbox's new-mail count is the Dock badge; closing the window keeps Hyperbox running, and a click on the Dock icon brings it back; "Open at login" in Settings › Notifications adds Hyperbox to the login items; a `mailto:` link in the browser starts a new message when Hyperbox is the default mail app (System Settings › Desktop & Dock › Default email app, or Mail › Settings › General). The app follows the system appearance (light or dark) and the accent colour.

Updates: the app looks for a new version at start and every 6 hours, downloads it in the background, and replaces `Hyperbox.app` when Hyperbox quits ([ADR 0017](adr/0017-distribution-and-updates.md)).

To remove Hyperbox by hand: move `Hyperbox.app` to the Bin. Your mail and settings stay in `~/.hyperbox`; the secrets stay in the keychain.

## Keyring (Linux)

Hyperbox keeps account passwords and sign-in tokens in the Secret Service keyring (on macOS: the login keychain, with nothing to set up). GNOME and KDE Plasma start one. On a tiling window manager (Sway, Hyprland, i3, niri) or another desktop without one, install and start a keyring before you add an account:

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
update-desktop-database "$data_dir/applications"
```

`$bin_dir` must be on your desktop session's `PATH` for launchers that run `Exec=hyperbox`. An AppImage does not replace this desktop entry: remove it first if you change to the AppImage.

The icons are the app icon at 16 to 512 px and as an SVG (`scalable`), and the tray glyphs (`symbolic`). They replace the icons of an earlier install.

### Why each file

- **The desktop entry** is `DBusActivatable`. A launcher or dock reaches a running Hyperbox over D-Bus and opens its window at once. When Hyperbox does not run, the bus starts it ([ADR 0009](adr/0009-background-process-and-launcher.md)).
- **Mail links.** The desktop entry says Hyperbox opens `mailto:` links (`MimeType=x-scheme-handler/mailto`): a mail link in a browser or another app then starts a new message in Hyperbox. To make Hyperbox the default for mail links, run `xdg-mime default email.hyperbox.Hyperbox.desktop x-scheme-handler/mailto` (or choose it in your desktop's default apps).
- **The `hyperbox:` link.** The desktop entry handles `x-scheme-handler/hyperbox`. After a Google or Microsoft sign-in, the browser page's "Open Hyperbox" button opens `hyperbox://return`, which brings the running Hyperbox to the front. `update-desktop-database` (from `desktop-file-utils`) lets `xdg-open` find the handler.
- **The portal** uses the desktop entry to identify Hyperbox for notifications, the background permission and start at login.
- **The tray icon** is the one-color glyph: a box with paper inside while new mail waits, an empty box when the inbox is clear. The desktop gives the installed symbolic icon its panel's text color. Without the installed icons, the glyph is white on a dark desktop and black on a light one.

Closing the window keeps Hyperbox running with its tray icon. Quit from the tray menu or with <kbd>Ctrl</kbd>+<kbd>Q</kbd>.
