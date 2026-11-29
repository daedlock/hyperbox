#!/bin/sh
# Hyperbox installer: curl -fsSL https://hyperbox.email/install.sh | sh
#
# It installs the AppImage for your user, in ~/.local/share/hyperbox (a folder you can write to,
# so the app updates itself in place), links ~/.local/bin/hyperbox to it, and adds Hyperbox to
# your launcher. Run it again to update or repair; `sh -s -- --uninstall` removes it. When
# Hyperbox is installed already in another place (an AppImage manager, the AUR package), it stops
# and changes nothing; `--force` installs its own copy anyway.
# docs/install.md has the same steps by hand. Everything runs from main() at the end, so a cut
# download runs nothing.
#
# Environment (all optional):
#   HYPERBOX_VERSION=X.Y.Z      install this release, not the latest (the same as --version)
#   HYPERBOX_RELEASE_BASE_URL   a mirror of https://github.com/daedlock/hyperbox/releases, with
#                               the same layout: latest/download/<file>, download/vX.Y.Z/<file>
#   HYPERBOX_INSTALL_DIR        the AppImage's folder (default ~/.local/share/hyperbox)
#   HYPERBOX_BIN_DIR            where the `hyperbox` link goes (default ~/.local/bin)
#   NO_COLOR=1                  no colors
# Use the same HYPERBOX_INSTALL_DIR and HYPERBOX_BIN_DIR for --uninstall.
set -eu

REPO="daedlock/hyperbox"
APP_ID="email.hyperbox.Hyperbox"
# The first version whose AppImage has `--register`. An older one starts the whole app with it.
REGISTER_SINCE="0.1.2"
# The AppImage is built on Ubuntu 22.04.
GLIBC_MIN="2.35"
USERNS_SYSCTL="/proc/sys/kernel/apparmor_restrict_unprivileged_userns"
APPARMOR_PROFILE="/etc/apparmor.d/hyperbox"
# The line that the app writes in a desktop entry it owns (crates/app/src/appimage.rs).
MARKER="X-Hyperbox-AppImage=true"

usage() {
    cat <<EOF
Install Hyperbox, mail and calendar for Linux.

  curl -fsSL https://hyperbox.email/install.sh | sh
  curl -fsSL https://hyperbox.email/install.sh | sh -s -- [options]

Options:
  --version X.Y.Z   install this release, not the latest (the app then updates itself)
  --uninstall       remove Hyperbox; your mail, settings and secrets stay
  --force           install, also when Hyperbox is installed already in another place
  -h, --help        show this help

Environment:
  HYPERBOX_VERSION=X.Y.Z      the same as --version
  HYPERBOX_RELEASE_BASE_URL   a mirror of https://github.com/daedlock/hyperbox/releases
                              (latest/download/<file>, download/vX.Y.Z/<file>)
  HYPERBOX_INSTALL_DIR        the AppImage's folder (default ~/.local/share/hyperbox)
  HYPERBOX_BIN_DIR            where the hyperbox link goes (default ~/.local/bin)
  NO_COLOR=1                  no colors
Give --uninstall the same HYPERBOX_INSTALL_DIR and HYPERBOX_BIN_DIR.

Run it again to update or repair an install.
EOF
}

# --- output -----------------------------------------------------------------------------------

setup_colors() {
    if [ -t 1 ] && [ -z "${NO_COLOR:-}" ] && [ "${TERM:-dumb}" != dumb ]; then
        bold=$(printf '\033[1m') dim=$(printf '\033[2m') reset=$(printf '\033[0m')
        green=$(printf '\033[32m') yellow=$(printf '\033[33m') red=$(printf '\033[31m')
        accent=$(printf '\033[38;5;105m')
    else
        bold="" dim="" reset="" green="" yellow="" red="" accent=""
    fi
}

header() {
    printf '\n'
    printf '   %s┌───────┐%s\n' "$accent" "$reset"
    printf '   %s│ ┌───┐ │%s  %sHyperbox%s installer\n' "$accent" "$reset" "$bold" "$reset"
    printf '   %s└─┴───┴─┘%s  %shyperbox.email%s\n' "$accent" "$reset" "$dim" "$reset"
    printf '\n'
}

say() { printf '  %s>%s %s\n' "$green" "$reset" "$1"; }
note() { printf '    %s\n' "$1"; }
warn() { printf '  %s!%s %s\n' "$yellow" "$reset" "$1"; }
cmd() { printf '\n      %s%s%s\n\n' "$bold" "$1" "$reset"; }
# err WHAT [NEXT STEP]: stops the installer.
err() {
    printf '  %sx%s %s\n' "$red" "$reset" "$1" >&2
    [ -z "${2:-}" ] || printf '    %s\n' "$2" >&2
    exit 1
}

have() { command -v "$1" >/dev/null 2>&1; }

# A question for the person at the terminal; "no" without one (curl | sh has no stdin).
ask() {
    if ! (: </dev/tty) 2>/dev/null; then
        return 1
    fi
    printf '  %s?%s %s [y/N] ' "$yellow" "$reset" "$1" >/dev/tty
    read -r answer </dev/tty || return 1
    case "$answer" in
        y | Y | yes | Yes) return 0 ;;
        *) return 1 ;;
    esac
}

# --- downloads --------------------------------------------------------------------------------

# fetch URL FILE: retries, a connect timeout, and a stop when the transfer stalls for a minute.
fetch() {
    if have curl; then
        if [ -t 2 ]; then progress="-#"; else progress="-sS"; fi
        curl -fL "$progress" --retry 3 --retry-delay 2 --connect-timeout 15 \
            --speed-limit 1024 --speed-time 60 --proto-redir =https -o "$2" "$1"
    else
        wget -q --tries=3 --timeout=60 -O "$2" "$1"
    fi
}

sha256() {
    if have sha256sum; then
        sha256sum "$1" | awk '{ print $1 }'
    elif have shasum; then
        shasum -a 256 "$1" | awk '{ print $1 }'
    else
        openssl dgst -sha256 "$1" | awk '{ print $NF }'
    fi
}

# dir_path NAME VALUE: VALUE without trailing slashes and absolute (from the current folder), so
# the paths that the installer writes and compares have no `//`. The AppImage's path goes into a
# desktop entry and an AppArmor profile, which cannot hold some characters.
dir_path() {
    p=$2
    while [ "${p%/}" != "$p" ] && [ "$p" != / ]; do p=${p%/}; done
    case "$p" in
        "") err "$1 is empty." "Unset it, or give it a folder." ;;
        /*) ;;
        *) p="$PWD/$p" ;;
    esac
    case "$p" in
        *[\"\`\$\\%*?[{}^]* | *]*) err "$1 has a character Hyperbox cannot use in a path: $p" "Choose a folder without \" \` \$ \\ % * ? [ ] { } ^." ;;
    esac
    printf '%s\n' "$p"
}

# version_ge A B: A is B or later (X.Y.Z).
version_ge() {
    printf '%s\n%s\n' "$2" "$1" | sort -t. -k1,1n -k2,2n -k3,3n -C
}

# --- main -------------------------------------------------------------------------------------

main() {
    action=install
    force=no
    version="${HYPERBOX_VERSION:-}"
    while [ $# -gt 0 ]; do
        case "$1" in
            --uninstall) action=uninstall ;;
            --force) force=yes ;;
            --version)
                [ $# -ge 2 ] || { setup_colors; err "--version needs a version, for example --version 0.1.0"; }
                version=$2
                shift
                ;;
            --version=*) version=${1#--version=} ;;
            -h | --help) usage; exit 0 ;;
            *) setup_colors; err "unknown option: $1" "Run with --help to see the options." ;;
        esac
        shift
    done
    setup_colors
    header

    case "$(uname -s)" in
        Linux) os=linux ;;
        Darwin) os=macos ;;
        *) err "Hyperbox does not run on $(uname -s)." "It runs on Linux; macOS comes later." ;;
    esac
    case "$(uname -m)" in
        x86_64 | amd64) arch=x86_64 ;;
        aarch64 | arm64) arch=aarch64 ;;
        *) err "Hyperbox has no build for $(uname -m)." "It runs on x86_64 Linux. Tell us what you use: https://github.com/$REPO/issues" ;;
    esac
    if [ "$(id -u)" = 0 ]; then
        err "Do not run this as root: Hyperbox installs for your user." \
            "Run it again as yourself, without sudo. It asks before it uses sudo."
    fi
    if [ -n "$version" ]; then
        case "$version" in
            v*) version=${version#v} ;;
        esac
        printf '%s\n' "$version" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+$' ||
            err "version \"$version\" is not X.Y.Z" "For example: --version 0.1.0"
    fi

    case "$os" in
        linux) linux_main ;;
        macos) macos_main ;;
    esac
}

# macOS: a later release brings a DMG. This function will download it like the AppImage (same
# checksum step), copy Hyperbox.app to /Applications with ditto and link ~/.local/bin/hyperbox to
# its binary.
macos_main() {
    err "Hyperbox for macOS is coming soon." "Follow the releases: https://github.com/$REPO/releases"
}

linux_main() {
    if [ "$arch" != x86_64 ]; then
        err "Hyperbox for ARM Linux (aarch64) is not out yet; it is coming." \
            "Follow the releases: https://github.com/$REPO/releases"
    fi
    data_home="${XDG_DATA_HOME:-$HOME/.local/share}"
    config_home="${XDG_CONFIG_HOME:-$HOME/.config}"
    install_dir=$(dir_path HYPERBOX_INSTALL_DIR "${HYPERBOX_INSTALL_DIR:-$HOME/.local/share/hyperbox}") || exit 1
    app="$install_dir/Hyperbox.AppImage"
    bin_dir=$(dir_path HYPERBOX_BIN_DIR "${HYPERBOX_BIN_DIR:-$HOME/.local/bin}") || exit 1
    link="$bin_dir/hyperbox"
    entry="$data_home/applications/$APP_ID.desktop"
    service="$data_home/dbus-1/services/$APP_ID.service"

    case "$action" in
        install) linux_install ;;
        uninstall) linux_uninstall ;;
    esac
}

linux_install() {
    check_glibc
    have curl || have wget || err "This installer needs curl or wget." "Install curl with your package manager, then run it again."
    have sha256sum || have shasum || have openssl || err "This installer needs sha256sum to check the download." "Install coreutils, then run it again."
    check_other_install
    if have pacman && [ "$aur" = no ]; then
        say "Arch Linux: the AUR package is the native choice (pacman updates it):"
        cmd "yay -S hyperbox-bin"
        say "Installing the AppImage."
    fi

    releases="${HYPERBOX_RELEASE_BASE_URL:-https://github.com/$REPO/releases}"
    while [ "${releases%/}" != "$releases" ]; do releases=${releases%/}; done
    if [ -n "$version" ]; then
        base="$releases/download/v$version"
        label="Hyperbox $version"
    else
        base="$releases/latest/download"
        label="the latest Hyperbox"
    fi
    asset="Hyperbox-linux-$arch.AppImage"

    mkdir -p "$install_dir" || err "Cannot make $install_dir." "Check that you can write to its parent folder."
    # A folder next to the AppImage: the download goes in place with one rename, and a large
    # download does not fill /tmp.
    tmp=$(mktemp -d "$install_dir/.install.XXXXXX")
    mount_pid="" mount_dir=""
    trap 'unmount; rm -rf "$tmp"; rmdir "$install_dir" 2>/dev/null || true' EXIT
    trap 'exit 130' INT TERM

    if ! fetch "$base/SHA256SUMS" "$tmp/SHA256SUMS" 2>"$tmp/error"; then
        if [ -n "$version" ]; then
            err "Cannot download Hyperbox $version." "Check the version on https://github.com/$REPO/releases and your network, then run this again."
        fi
        err "Cannot reach GitHub to download Hyperbox." "Check your network, then run this again."
    fi
    expected=$(awk -v f="$asset" '$2 == f || $2 == "*" f { print $1; exit }' "$tmp/SHA256SUMS")
    [ -n "$expected" ] || err "The release has no $asset." "Pick another version, or see https://github.com/$REPO/releases"

    if [ -f "$app" ] && [ "$(sha256 "$app")" = "$expected" ]; then
        say "$label is installed already; checking the rest."
    else
        say "Downloading $label..."
        fetch "$base/$asset" "$tmp/$asset" ||
            err "The download did not finish." "Check your network, then run this again: it starts from the beginning."
        actual=$(sha256 "$tmp/$asset")
        if [ "$actual" != "$expected" ]; then
            err "The download is not the file of the release (SHA-256 is $actual, the release says $expected). Nothing was installed." \
                "Run this again. If it happens again, tell us: https://github.com/$REPO/issues"
        fi
        say "Checksum OK."
        chmod 755 "$tmp/$asset"
        mv -f "$tmp/$asset" "$app"
        say "Installed $app"
    fi

    install_link

    if fuse_ok; then
        inspect
        register
        check_sandbox
    else
        fuse_help
    fi
    appimagelauncher_help
    gapplication_help
    path_help
    session_help
    printf '\n'
    if [ "$registered" = yes ]; then
        say "${bold}Hyperbox is ready.${reset} Start it from your launcher, or run: hyperbox"
    else
        say "${bold}Hyperbox is installed.${reset} Run: hyperbox"
        note "The first start adds Hyperbox to your launcher."
    fi
    note "It updates itself. Run this installer again to repair it."
    if [ -n "$others" ] || [ "$aur" = yes ]; then
        printf '\n'
        warn "Two copies of Hyperbox are installed now, and each one updates itself. Keep only one."
        if [ "$aur" = yes ]; then
            note "To remove the AUR package: sudo pacman -R hyperbox-bin"
        fi
        printf '%s\n' "$others" | while IFS= read -r other; do
            [ -n "$other" ] || continue
            note "To remove the other one, use the tool that installed it, or: rm \"$other\""
        done
        note "To remove this one: curl -fsSL https://hyperbox.email/install.sh | sh -s -- --uninstall"
    fi
    printf '\n'
}

# --- another install --------------------------------------------------------------------------

# Another Hyperbox (an AppImage in another place, the AUR package) updates itself: a second copy
# means two updaters and two launcher entries. Without --force, say where it is and stop; never
# change the other copy or its files. Sets `others` (one path per line) and `aur`.
check_other_install() {
    aur=no
    if have pacman && pacman -Q hyperbox-bin >/dev/null 2>&1; then
        aur=yes
    fi
    app_real=$(readlink -f -- "$app" 2>/dev/null) || app_real=$app
    others=$(other_appimages | awk 'NF && !seen[$0]++')
    [ -n "$others" ] || [ "$aur" = yes ] || return 0
    if [ "$force" = yes ]; then
        [ "$aur" = no ] || warn "Hyperbox is installed with pacman (hyperbox-bin) already."
        printf '%s\n' "$others" | while IFS= read -r other; do
            [ -z "$other" ] || warn "Hyperbox is installed already at $other."
        done
        say "--force: installing a second copy."
        return 0
    fi
    if [ "$aur" = yes ]; then
        say "Hyperbox is installed with pacman (hyperbox-bin). Update it with:"
        cmd "yay -Syu hyperbox-bin"
    fi
    printf '%s\n' "$others" | while IFS= read -r other; do
        [ -z "$other" ] || say "Hyperbox is already installed at $other (it updates itself)."
    done
    say "${bold}Nothing to do.${reset}"
    if [ -e "$app" ]; then
        note "This installer's copy at $app is a second one. To remove it:"
        note "curl -fsSL https://hyperbox.email/install.sh | sh -s -- --uninstall"
    fi
    note "To install this installer's own copy anyway (two copies, two updaters), add --force:"
    note "curl -fsSL https://hyperbox.email/install.sh | sh -s -- --force"
    printf '\n'
    exit 0
}

# The Hyperbox AppImages in other places than $app: the ones that the launcher entry, the D-Bus
# service file, a running Hyperbox and the `hyperbox` on the PATH name.
other_appimages() {
    for file in "$entry" "$service"; do
        [ -f "$file" ] || continue
        exec_paths "$file" | while IFS= read -r p; do other_appimage "$p"; done
    done
    if have pgrep; then
        # The AppImage's runtime runs the AppImage file itself; the app in its mount has $APPIMAGE.
        for pid in $(pgrep -f -i hyperbox 2>/dev/null); do
            other_appimage "$(readlink "/proc/$pid/exe" 2>/dev/null)"
            other_appimage "$(tr '\0' '\n' <"/proc/$pid/environ" 2>/dev/null | sed -n 's/^APPIMAGE=//p')"
        done
    fi
    if on_path=$(command -v hyperbox 2>/dev/null); then
        other_appimage "$on_path"
    fi
}

# exec_paths FILE: the absolute paths in the Exec and TryExec lines of a desktop entry or D-Bus
# service file. Exec is split as the desktop entry spec does (words, "quoted" with \ escapes), so
# a path in `sh -c "... || exec ..." "<path>"` or in an action is found too. TryExec is one path.
exec_paths() {
    awk '
        /^TryExec=/ { print substr($0, 9); next }
        /^Exec=/ {
            s = substr($0, 6)
            while (s != "") {
                c = substr(s, 1, 1)
                if (c == " ") { s = substr(s, 2); continue }
                t = ""
                if (c == "\"") {
                    s = substr(s, 2)
                    while (s != "" && substr(s, 1, 1) != "\"") {
                        if (substr(s, 1, 1) == "\\") s = substr(s, 2)
                        t = t substr(s, 1, 1); s = substr(s, 2)
                    }
                    s = substr(s, 2)
                } else {
                    i = index(s, " "); if (i == 0) i = length(s) + 1
                    t = substr(s, 1, i - 1); s = substr(s, i + 1)
                }
                if (substr(t, 1, 1) == "/") print t
            }
        }' "$1"
}

# other_appimage PATH: prints PATH when it is a Hyperbox AppImage (an AppImage with "hyperbox" in
# its name) and not the installer's own.
other_appimage() {
    [ -n "$1" ] && [ -f "$1" ] || return 0
    real=$(readlink -f -- "$1" 2>/dev/null) || return 0
    [ "$real" != "$app" ] && [ "$real" != "$app_real" ] || return 0
    case "$(basename -- "$real" | tr '[:upper:]' '[:lower:]')$(basename -- "$1" | tr '[:upper:]' '[:lower:]')" in
        *hyperbox*) ;;
        *) return 0 ;;
    esac
    # A type 2 AppImage has "AI" and 2 at byte 8.
    [ "$(od -An -tx1 -j8 -N3 -- "$real" 2>/dev/null | tr -d ' \n')" = 414902 ] || return 0
    printf '%s\n' "$1"
}

check_glibc() {
    glibc=$(getconf GNU_LIBC_VERSION 2>/dev/null | awk '{ print $2 }') || glibc=""
    if [ -z "$glibc" ]; then
        err "This system has no glibc (Alpine and other musl systems): the AppImage needs it." \
            "Use a glibc distribution, or build from source: https://github.com/$REPO"
    fi
    version_ge "$glibc" "$GLIBC_MIN" ||
        err "Hyperbox needs glibc $GLIBC_MIN or later; this system has $glibc." \
            "Ubuntu 22.04, Debian 12, Fedora 36 and later have it."
}

install_link() {
    mkdir -p "$bin_dir"
    if [ -e "$link" ] && [ ! -L "$link" ]; then
        warn "$link is another install of Hyperbox (not a link); it stays."
        note "Remove it to use this one from a terminal: rm $link"
        return
    fi
    ln -sfn "$app" "$link"
}

# The AppImage runtime (static type2-runtime) needs /dev/fuse and fusermount3 or fusermount; it
# does not need libfuse2.
fuse_ok() {
    [ -e /dev/fuse ] && { have fusermount3 || have fusermount; }
}

fuse_help() {
    registered=no
    if [ ! -e /dev/fuse ] && { have fusermount3 || have fusermount; }; then
        warn "FUSE is installed, but /dev/fuse is missing (a container, or the fuse module is off)."
        note "Load it with: sudo modprobe fuse"
    else
        warn "The AppImage needs FUSE to start, and this system has no fusermount. Install it:"
        if have apt-get; then cmd "sudo apt install fuse3"
        elif have dnf; then cmd "sudo dnf install fuse3"
        elif have zypper; then cmd "sudo zypper install fuse3"
        elif have pacman; then cmd "sudo pacman -S fuse3"
        else cmd "the package \"fuse3\" (it gives fusermount3)"
        fi
    fi
    note "Then run this installer again: it checks the libraries, adds Hyperbox to your launcher"
    note "and checks the mail reader's sandbox. Without FUSE (slower start):"
    note "APPIMAGE_EXTRACT_AND_RUN=1 hyperbox"
}

# Mounts the AppImage once: its version, and the system libraries it needs (like `ldd`).
inspect() {
    app_version=""
    "$app" --appimage-mount >"$tmp/mount" 2>/dev/null &
    mount_pid=$!
    tries=0
    while [ ! -s "$tmp/mount" ] && [ $tries -lt 50 ] && kill -0 "$mount_pid" 2>/dev/null; do
        sleep 0.2
        tries=$((tries + 1))
    done
    dir=$(head -n 1 "$tmp/mount")
    mount_dir=$dir
    if [ -n "$dir" ] && [ -d "$dir/usr" ]; then
        app_version=$(sed -n 's:.*<version>\(.*\)</version>.*:\1:p' "$dir/usr/bin/sq.version" 2>/dev/null) || true
        if have ldd; then
            missing=$(for f in "$dir/usr/bin/hyperbox" "$dir/usr/libexec/QtWebEngineProcess" \
                "$dir"/usr/plugins/platforms/*.so; do
                [ -f "$f" ] && ldd "$f" 2>/dev/null
            done | sed -n 's/^[[:space:]]*\(.*\) => not found$/\1/p' | sort -u)
            if [ -n "$missing" ]; then
                warn "This system misses libraries that Hyperbox needs:"
                printf '%s\n' "$missing" | sed 's/^/      /'
                if have apt-get; then note "Find their packages with: apt-file search <name>"
                elif have dnf; then note "Find their packages with: dnf provides <name>"
                elif have zypper; then note "Find their packages with: zypper search --provides <name>"
                elif have pacman; then note "Find their packages with: pacman -F <name>"
                fi
                note "Install them, or Hyperbox will not start."
            else
                say "Libraries: all found."
            fi
        fi
    else
        warn "Cannot mount the AppImage to check it; FUSE may not work here."
    fi
    unmount
}

# Ends the mount of inspect, also when the installer stops in it (the EXIT trap). The runtime
# starts a FUSE process of its own (it leaves the process group), which ends only when the folder
# is unmounted; then the runtime that waits for it.
unmount() {
    if [ -n "$mount_dir" ] && grep -qF " $mount_dir " /proc/self/mounts 2>/dev/null; then
        fusermount3 -u "$mount_dir" 2>/dev/null || fusermount -u "$mount_dir" 2>/dev/null ||
            fusermount3 -uz "$mount_dir" 2>/dev/null || fusermount -uz "$mount_dir" 2>/dev/null || true
    fi
    if [ -n "$mount_pid" ]; then
        kill "$mount_pid" 2>/dev/null || true
        wait "$mount_pid" 2>/dev/null || true
    fi
    mount_pid="" mount_dir=""
}

# The launcher entry, the D-Bus service file and the icons, from the AppImage itself.
register() {
    registered=no
    if [ -z "$app_version" ] || ! version_ge "$app_version" "$REGISTER_SINCE"; then
        return
    fi
    status=0
    "$app" --register >"$tmp/register" 2>&1 || status=$?
    case "$status" in
        0) registered=yes; say "Added Hyperbox to your launcher." ;;
        2)
            warn "Your launcher has the entry of another Hyperbox install; it stays:"
            note "$entry"
            note "Remove it, then run this installer again, to use this one."
            ;;
        *)
            warn "Cannot add Hyperbox to your launcher:"
            sed 's/^/      /' "$tmp/register"
            note "The first start tries again."
            ;;
    esac
}

# Ubuntu 23.10 and later: the mail reader's sandbox (Chromium's) needs user namespaces, and
# AppArmor allows them only with a profile. The app has the profile (`--apparmor-profile`) and
# shows the same command (crates/app/src/sandbox.rs).
check_sandbox() {
    [ -r "$USERNS_SYSCTL" ] && [ "$(cat "$USERNS_SYSCTL")" = 1 ] || return 0
    profile=$("$app" --apparmor-profile 2>"$tmp/apparmor") || {
        warn "Cannot make the AppArmor profile for $app:"
        head -n 3 "$tmp/apparmor" | sed 's/^/      /'
        note "Hyperbox shows the command at its first start."
        return 0
    }
    if [ -r "$APPARMOR_PROFILE" ] && [ "$(cat "$APPARMOR_PROFILE")" = "$profile" ]; then
        say "AppArmor profile: in place."
        return 0
    fi
    # Another rule may allow it already: test as Chromium does (a user namespace, then a mount
    # namespace in it).
    if have unshare && unshare --user --map-root-user unshare --mount true 2>/dev/null; then
        return 0
    fi
    warn "This system (AppArmor) blocks the sandbox of Hyperbox's mail reader. Allow it once"
    note "with an AppArmor profile for the AppImage (it adds no other rule):"
    apparmor_cmd="\"$app\" --apparmor-profile | sudo tee $APPARMOR_PROFILE >/dev/null && sudo apparmor_parser -r $APPARMOR_PROFILE"
    cmd "$apparmor_cmd"
    if have sudo && ask "Run it now with sudo?"; then
        if printf '%s\n' "$profile" | sudo tee "$APPARMOR_PROFILE" >/dev/null &&
            sudo apparmor_parser -r "$APPARMOR_PROFILE"; then
            say "AppArmor profile installed."
            return 0
        fi
        warn "The command did not finish; run it yourself."
    else
        note "Run it before the first start; Hyperbox does not start its mail reader without it."
    fi
}

# AppImageLauncher added its own entry for an AppImage before 0.1.2, which says
# X-AppImage-Integrate=false (packaging/appimage/build.sh): a second "Hyperbox" in the launcher.
# It is the person's file; only show it.
appimagelauncher_help() {
    for old in "$data_home"/applications/appimagekit_*-Hyperbox.desktop; do
        [ -f "$old" ] || continue
        warn "AppImageLauncher added a second Hyperbox entry to your launcher. To remove it:"
        cmd "rm \"$old\""
    done
}

# The launcher entry asks a running Hyperbox over D-Bus with gapplication (GLib); without it, a
# launch starts the AppImage, which then hands over to the running Hyperbox: seconds, not ms.
gapplication_help() {
    have gapplication && return 0
    warn "gapplication (GLib) is missing: Hyperbox starts, but opening it while it runs is slower."
    if have apt-get; then cmd "sudo apt install libglib2.0-bin"
    elif have dnf; then cmd "sudo dnf install glib2"
    elif have zypper; then cmd "sudo zypper install glib2-tools"
    elif have pacman; then cmd "sudo pacman -S glib2"
    else cmd "the package that gives gapplication (GLib)"
    fi
}

path_help() {
    case ":$PATH:" in
        *":$bin_dir:"*) return ;;
    esac
    [ -L "$link" ] || return 0
    warn "$bin_dir is not on your PATH, so \"hyperbox\" does not run from a terminal yet. Add it:"
    # \$HOME in the line that goes in the shell's config, when the folder is in the home folder.
    shown=$bin_dir
    case "$bin_dir" in
        "$HOME"/*) shown="\$HOME${bin_dir#"$HOME"}" ;;
    esac
    case "${SHELL:-}" in
        */zsh) cmd "echo 'export PATH=\"$shown:\$PATH\"' >> ~/.zshrc && . ~/.zshrc" ;;
        */fish) cmd "fish_add_path -U \"$bin_dir\"" ;;
        *) cmd "echo 'export PATH=\"$shown:\$PATH\"' >> ~/.bashrc && . ~/.bashrc" ;;
    esac
}

# A desktop without a keyring of its own needs one before the first account.
session_help() {
    case "${XDG_CURRENT_DESKTOP:-}" in
        *sway* | *Hyprland* | *i3* | *niri* | *river*)
            note "On ${XDG_CURRENT_DESKTOP}, start a keyring (gnome-keyring or KeePassXC) before you add an account."
            ;;
    esac
}

# --- uninstall --------------------------------------------------------------------------------

linux_uninstall() {
    # The running app's command line starts with the AppImage's path; its name is not "hyperbox".
    if have pgrep && pgrep -f -- "^$app( |\$)" >/dev/null 2>&1; then
        err "Hyperbox is running." "Quit it first (tray menu > Quit, or Ctrl+Q), then run this again."
    fi
    removed=0
    if [ -e "$app" ]; then
        rm -f "$app"
        say "Removed $app"
        removed=1
    fi
    rmdir "$install_dir" 2>/dev/null || true
    if [ -L "$link" ] && [ "$(readlink "$link")" = "$app" ]; then
        rm -f "$link"
        say "Removed $link"
    fi

    # The launcher files: only the ones that the AppImage at this path wrote (the same test as
    # the app: a tool that edits desktop entries may drop the marker, not the path).
    owned=no
    if [ -f "$entry" ]; then
        if grep -qxF "TryExec=$app" "$entry" || grep -qF "\"$app\"" "$entry" ||
            { grep -qx "$MARKER" "$entry" && ! grep -q '^TryExec=' "$entry"; }; then
            owned=yes
        else
            warn "The launcher entry $entry is of another install; it stays."
        fi
    elif [ -f "$service" ] && grep -qF "\"$app\"" "$service"; then
        owned=yes
    fi
    if [ "$owned" = yes ]; then
        rm -f "$entry" "$service"
        for icon in "$data_home"/icons/hicolor/*/apps/"$APP_ID".* "$data_home"/icons/hicolor/*/apps/"$APP_ID"-*; do
            [ -f "$icon" ] && rm -f "$icon"
        done
        say "Removed the launcher entry, the D-Bus service file and the icons."
        removed=1
    fi
    autostart="$config_home/autostart/$APP_ID.desktop"
    if [ -f "$autostart" ] && grep -qF "$app" "$autostart"; then
        rm -f "$autostart"
        say "Removed the start-at-login entry."
    fi
    # Updates that the app downloaded and did not apply.
    if [ -d /var/tmp/velopack/Hyperbox ] && [ -w /var/tmp/velopack/Hyperbox ]; then
        rm -rf /var/tmp/velopack/Hyperbox
        say "Removed the waiting updates in /var/tmp/velopack/Hyperbox"
    fi
    if [ -f "$APPARMOR_PROFILE" ] && grep -qF "\"$app\"" "$APPARMOR_PROFILE"; then
        warn "The AppArmor profile for Hyperbox is still installed. To remove it:"
        cmd "sudo apparmor_parser -R $APPARMOR_PROFILE && sudo rm $APPARMOR_PROFILE"
        if have sudo && ask "Run it now with sudo?"; then
            sudo apparmor_parser -R "$APPARMOR_PROFILE" && sudo rm -f "$APPARMOR_PROFILE" &&
                say "Removed the AppArmor profile."
        fi
    fi

    if [ "$removed" = 0 ]; then
        say "Hyperbox was not installed by this installer; nothing to remove."
    else
        printf '\n'
        say "${bold}Hyperbox is removed.${reset}"
    fi
    note "Your mail, settings and secrets stay. To remove them too (this cannot be undone):"
    note "  mail data:  rm -rf \"$data_home/Hyperbox\""
    note "  settings:   rm -rf \"$config_home/Hyperbox\" \"$config_home/hyperbox\""
    note "  cache:      rm -rf \"${XDG_CACHE_HOME:-$HOME/.cache}/Hyperbox\""
    note "  secrets:    secret-tool clear application hyperbox"
    printf '\n'
}

main "$@"
