# Install

Hyperbox runs on Linux (x86_64 and aarch64). Each release is on the [releases page](https://github.com/daedlock/hyperbox/releases), with a `SHA256SUMS` file. The channels are in [ADR 0017](adr/0017-distribution-and-updates.md).

| System | Package |
| --- | --- |
| Arch Linux and Arch-based (Manjaro, EndeavourOS, CachyOS) | AUR: `hyperbox-bin` |
| Ubuntu 22.04 and later, Debian 12 and later, Fedora, openSUSE, others | AppImage |

## Arch Linux (AUR)

```sh
yay -S hyperbox-bin        # or: paru -S hyperbox-bin
```

The package holds the same files as the AppImage, with their own Qt and Qt WebEngine, in `/opt/hyperbox`, and installs the desktop entry, the D-Bus service file and the icons. pacman updates it; the app does not update itself.

## AppImage (Ubuntu, Debian, Fedora and others)

1. Download `Hyperbox-linux-x86_64.AppImage` (or `Hyperbox-linux-aarch64.AppImage` on ARM) from the [releases page](https://github.com/daedlock/hyperbox/releases).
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
