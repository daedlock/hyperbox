# Make a release

The release workflow (`.github/workflows/release.yml`, [ADR 0017](adr/0017-distribution-and-updates.md)) makes a release in one run: it tags the next version, builds Hyperbox once for each architecture, each on a native runner (Linux x86_64 and macOS arm64 now; Linux aarch64 is ready but off, see below). Each build job runs **one** cargo build in an Ubuntu 22.04 container with Qt 6.12.0 from Qt's own builds (`packaging/appimage/build.sh`). linuxdeploy puts Qt and Qt WebEngine next to the binary in an AppDir, and the job makes all of the architecture's files from that one AppDir:

| File | For |
| --- | --- |
| `Hyperbox-X.Y.Z-linux-<arch>.AppImage` | Ubuntu, Debian, Fedora, other Linux. Made by `vpk pack` (Velopack). |
| `Hyperbox-X.Y.Z-linux-<arch>-full.nupkg`, `…-delta.nupkg`, `releases.linux-<arch>.json`, `assets.linux-<arch>.json` | The AppImage's updates: the packages and the feed that installed AppImages read. |
| `hyperbox-X.Y.Z-<arch>.tar.gz` | The AUR package `hyperbox-bin`: the same AppDir in `opt/hyperbox`. |
| `install.sh` | The one-line installer (`packaging/install.sh` of the release commit). `https://hyperbox.email/install.sh` redirects to the latest release's copy (`_redirects` in `daedlock/hushbox-site`). |

Every file that people download names its version (owner, 2026-12-05), so a download says what it installs. Only the files that must keep one name do not: `install.sh` (its stable URL), `SHA256SUMS` and the Velopack feed files (`releases.*.json`, `assets.*.json`, `RELEASES-*`), whose names the installed apps look for. vpk names the AppImage without the version, and `build.sh` renames it; nothing refers to its name. The installer finds the versioned file in `SHA256SUMS` and still installs the older releases, whose files have no version. The download page reads the latest version from GitHub's API to link the versioned files.

It adds `SHA256SUMS` and publishes the GitHub release with all the files and notes made from the merged pull requests. Installed AppImages see the release when it is published, so they update at once.

## Updates (Velopack)

The feed is the GitHub releases of `daedlock/hyperbox`: the app asks GitHub's API for the latest releases and reads `releases.linux-<arch>.json` from them (`crates/app/src/updater.rs`). Each architecture is a Velopack channel (`linux-x86_64`, `linux-aarch64`). The pack ID `Hyperbox` and the channel names are in every installed AppImage: never change them.

- Before it packs, the build downloads the last published release's full package (`vpk download github`), so `vpk pack` also makes a delta package from it. The first release has no delta.
- `prepare` makes the release as a draft; each build job uploads its architecture's AppImage, update packages, feed and AUR tarball to it; `publish` adds `SHA256SUMS` and `install.sh` and makes it public. Installed AppImages see the new version only then, with every file in place. The last release's full package (downloaded for the delta) stays out.
- A pre-release is not in the feed. To take back a bad release, delete it or mark it a pre-release; an AppImage that already updated stays on that version until a newer one comes.
- The tarball has no Velopack files (`usr/bin/UpdateNix`, `usr/bin/sq.version`), so the AUR package never updates itself; the Arch source package (`PKGBUILD.source`) is built without the `updater` feature.

### Test an update before a release

`HYPERBOX_UPDATE_FEED` points the app at another feed: a folder or a URL. Pack two versions into one folder, start the older AppImage with the variable, and quit it:

```sh
HYPERBOX_UPDATE_FEED=/path/to/feed ./Hyperbox-0.1.20-linux-x86_64.AppImage
```

The workflow runs in the repo `daedlock/hyperbox`, where all work happens, so each binary is built from the source that people can see (GPL-3.0).

## For distribution packagers

A package manager updates a packaged Hyperbox, so the package must not update itself. Hyperbox finds how it was installed when it starts (`crates/app/src/install.rs`). All the settings below apply at build time. There is no run-time setting that changes the install kind.

### Turn off the updater

- **The cargo feature `updater`** (on by default). Build with `--no-default-features` to remove it: the binary then has no Velopack code.
- **`HYPERBOX_DISABLE_AUTOUPDATE=1`** in the build environment. It has the same effect as the feature off, for a build that keeps the default features (as Telegram's `TDESKTOP_DISABLE_AUTOUPDATE`). Only the value `1` turns the updater off.

### Tell the person how to update

- **`HYPERBOX_UPDATE_EXPLANATION="text"`** in the build environment (as Zed's `ZED_UPDATE_EXPLANATION`). The updater is then off, also when the `updater` feature is in the build. Settings › About shows the package state with this text in place of an update command. Keep the text short: it wraps, and a text of more than 3 lines is a packaging bug. A text of only spaces counts as no text.
- **The marker `/opt/hyperbox/package.json`**, for a package that installs the release build in `/opt/hyperbox` (the AUR package `hyperbox-bin` writes it). Hyperbox reads it only when the running program is in `/opt/hyperbox`, so an AppImage on the same computer stays an AppImage. Each field is optional:

  | Field | What About shows |
  | --- | --- |
  | `manager` | Nothing. It names the package manager for people who read the file. |
  | `label` | The tag next to the version ("AUR"). Without it: "distribution package". |
  | `source` | Where the package came from: "Installed from the AUR." Without it: "Packaged by your distribution." |
  | `update` | The exact command that updates Hyperbox, with a copy button. Without it: no command. |
  | `version` | The installed package version. When the package manager installs a newer version than the one that runs, About shows "Restart to update". |

  Example:

  ```json
  {"manager": "pacman", "label": "AUR", "source": "the AUR", "update": "yay -Syu hyperbox-bin", "version": "0.1.0"}
  ```

  A marker that is not valid JSON still makes the install a package, with no command.

### Detection order

The first rule that matches wins:

1. `HYPERBOX_UPDATE_EXPLANATION` is set and not blank: a package.
2. `/opt/hyperbox/package.json` exists and the running program is in `/opt/hyperbox`: a package.
3. Velopack's install context (an AppImage that `vpk pack` made), and the updater is in the build and not turned off: an AppImage that updates itself.
4. Anything else: a source build. It does no update checks.

### What a package install does on the network

A package install never downloads an update and never replaces its files. It asks GitHub for the latest release of `daedlock/hyperbox` (one request every 6 hours, and when the person presses "Check for updates") to say that a newer version exists. The person can stop the automatic checks with the "Check for new versions" switch in Settings › About.

### Examples

Fedora (RPM spec, `%build`):

```sh
export HYPERBOX_DISABLE_AUTOUPDATE=1
export HYPERBOX_UPDATE_EXPLANATION="Update Hyperbox with your package manager: sudo dnf upgrade hyperbox"
cargo build --release --locked -p hyperbox
```

Debian (`debian/rules`), with the feature off:

```make
export HYPERBOX_UPDATE_EXPLANATION = Update Hyperbox with your package manager: sudo apt upgrade hyperbox

override_dh_auto_build:
	cargo build --release --locked -p hyperbox --no-default-features
```

`HYPERBOX_UPDATE_EXPLANATION` alone also turns the updater off. Set `HYPERBOX_DISABLE_AUTOUPDATE=1` or remove the feature too, so that the binary has no Velopack code.


## Secrets

The values are in the public repo, in the environment `release` (Settings → Environments). Only `main` and tags `v*` may use that environment, and the workflow asks for it only for a release (not for a dry run), so a branch or a pull request never sees them, and a pull request from a fork gets no secrets at all. Nobody can read a secret back, and logs show it as `***`.

| Secret | Value |
| --- | --- |
| `HYPERBOX_GOOGLE_CLIENT_ID` | The client ID of the Google "Desktop app" OAuth client. |
| `HYPERBOX_GOOGLE_CLIENT_SECRET` | Its client secret. Google says that the secret of an installed app is not a secret, but its token endpoint asks for it. |
| `HYPERBOX_MICROSOFT_CLIENT_ID` | The application (client) ID of the Microsoft Entra public client. |
| `HYPERBOX_LOGO_DEV_TOKEN` | Optional: the publishable logo.dev key (`pk_…`) for sender logos. |

None of these is confidential: a client ID is in every sign-in URL, and anyone can read all of them from the binary. They stay out of git so that forks and source builds make their own clients and do not use Hyperbox's quota and consent screen.

`crates/auth/build.rs` and `crates/app/build.rs` read them at build time. A build without them still works: sign-in then reads the environment or `~/.hyperbox/*.env` (`~/.hyperbox-devel/` in a debug build) at run time. The environment and those files also come before the built-in client.

## The version

The version lives in the git tags, not in `Cargo.toml`: its `[workspace.package] version` is the placeholder `0.0.0-dev` on purpose. Every crate gets `CARGO_PKG_VERSION` as a compile input, so a version in `Cargo.toml` made each release compile the whole workspace again (about 4 minutes), code change or not. The release build passes the tag as `HYPERBOX_VERSION`; only `crates/app/src/main.rs` reads it (`option_env!`) and hands it to `hyperbox_core::set_version()`, which About, the update check and the HTTP clients' User-Agent read. A build by hand reports `0.0.0-dev`. `packaging/appimage/build.sh` and `packaging/aur/PKGBUILD.source` set the variable for the binary they build.

## Make the release

1. Open Actions → **Release** → **Run workflow**, on `main`.
2. Choose `bump` (`patch`, `minor` or `major`), or write the exact `version` (for example `0.2.0`; it wins over `bump`). Leave `dry_run` off. Run it.

The run does the rest:

| Job | What it does |
| --- | --- |
| `prepare` | Takes the last version from the highest `vX.Y.Z` tag, computes the next one, tags the commit `vX.Y.Z` as `github-actions[bot]`, pushes the tag and makes the draft release. No commit: the version is the tag. |
| `build (x86_64)` (and `build (aarch64)` when it is on) | Build that commit (see above) with `HYPERBOX_VERSION=X.Y.Z`, and upload the files to the draft. |
| `publish` | Adds `SHA256SUMS` (every architecture's lines) and `install.sh`, and publishes the draft. |

**Dry run:** run it with `dry_run` on, from any branch. `prepare` computes the version but makes no tag and no release, and the builds use no secrets. The files are the run's artifacts: download them to test an AppImage or the AUR package.

**A tag by hand** also works: push a tag `vX.Y.Z`; its version is the release's.

If a build fails after `prepare` pushed the tag, the tag and the draft stay (a draft is invisible to installed AppImages): use "Re-run failed jobs" when the cause was outside the code. When the code must change, delete the draft and the tag, merge the fix and run the workflow again.

Nothing remains by hand: the `aur` job updates the AUR package `hyperbox-bin` after `publish` (below). A release is one click.

## aarch64 (off)

The matrix has an aarch64 entry, commented out. Qt's aarch64 build of 6.12 (from aqtinstall) needs glibc 2.38, and the build image is Ubuntu 22.04 (glibc 2.35): qmake does not start there (seen in the first dry run, 2026-11-29). To turn it on: give the Dockerfile an Ubuntu 24.04 base for arm64 (its package names differ, for example `libasound2t64`), then remove the `#` from the two matrix lines. An aarch64 AppImage then needs Ubuntu 24.04, Debian 13 or later. The scripts, the channels (`linux-aarch64`) and the PKGBUILD already handle it.

## Runners and caches

The build jobs run on `${{ vars.RUNNER_X64 || 'ubuntu-latest' }}` and `${{ vars.RUNNER_ARM64 || 'ubuntu-22.04-arm' }}`: GitHub's free runners (ARM runners are free in public repos). To use faster runners, set the repo variables (Settings → Secrets and variables → Actions → Variables). For Blacksmith (after its GitHub app is installed), for example:

| Variable | Value |
| --- | --- |
| `RUNNER_X64` | `blacksmith-16vcpu-ubuntu-2404` |
| `RUNNER_ARM64` | `blacksmith-16vcpu-ubuntu-2404-arm` |

The build runs in its own Ubuntu 22.04 container, so the runner's Ubuntu version does not change the files. Remove the variables to go back to GitHub's runners.

Caches keep a release run from compiling everything again:

- **The build image** (Ubuntu 22.04, Qt, linuxdeploy, vpk with .NET; `packaging/appimage/Dockerfile`) is in GHCR: `ghcr.io/daedlock/hyperbox-build:<qt-version>-<arch>-<Dockerfile hash>`. A run pulls it; only a changed Dockerfile builds and pushes a new tag (once for each architecture). vpk and .NET are in the image, so no run downloads them.
- **Compiled code: sccache** with the GitHub Actions cache (`mozilla-actions/sccache-action`). The container runs the runner's sccache binary with the cache token, and both Rust and the C++ that cxx-qt compiles through `cc` go through it (`RUSTC_WRAPPER`, `CARGO_BUILD_RUSTC_WRAPPER`). sccache hashes every file a crate reads, also the sign-in clients that `crates/auth/build.rs` writes, so a changed secret compiles again. The end of the build step prints `sccache --show-stats` (hit rate).
- **Downloaded crates: `Swatinem/rust-cache`** with `cache-targets: false` (the registry and git sources only, no multi-GB `target/`), one key for each architecture.

Each job has a `timeout-minutes` and only the permissions it needs (`prepare` and `publish`: contents write; `build`: packages write for GHCR). Runs do not overlap (`concurrency: release`).

The caches work on Blacksmith too: Blacksmith serves the GitHub Actions cache from its own storage. Blacksmith's own drop-ins (`useblacksmith/cache`, its Docker layer cache) are optional.

## Build on your machine

```sh
packaging/appimage/docker.sh      # dist/appimage/ and dist/hyperbox-<version>-<arch>.tar.gz, needs Docker
```

It builds for the machine's architecture and reads the same names as the workflow, from the environment or from the project's `.env`.

## AUR

The `aur` job (an Arch Linux container) clones `hyperbox-bin` from the AUR, runs `packaging/aur/publish.sh` (it sets `pkgver`, `pkgrel=1` and the checksums of the tarballs, leaves out an architecture without a tarball, writes `.SRCINFO` and commits as "Hyperbox Release Bot <hello@hyperbox.email>"), and pushes to `master`. The first push creates the package. In a dry run it stops before the push and shows the commit.

It needs, in the public repo:

| Name | Kind | Value |
| --- | --- | --- |
| `AUR_SSH_PRIVATE_KEY` | secret of the `release` environment | An ed25519 key used only for this. Its public key is on the AUR account `dlock` (https://aur.archlinux.org/account). |
| `AUR_KNOWN_HOSTS` | repo variable | The output of `ssh-keyscan aur.archlinux.org`. The push checks the host against it (`StrictHostKeyChecking=yes`). |

By hand (the same script):

```sh
git clone ssh://aur@aur.archlinux.org/hyperbox-bin.git ~/aur/hyperbox-bin
packaging/aur/publish.sh 0.1.0 ~/aur/hyperbox-bin   # reads the release's SHA256SUMS, commits
cd ~/aur/hyperbox-bin && makepkg -si && git push
```

`hyperbox-bin` installs the release tarball in `/opt/hyperbox`, with its own Qt: an Arch Qt upgrade does not break it. It depends only on the system libraries that the bundled Qt leaves out.

### The package marker

A package that a package manager installs writes `package.json` next to `AppRun` (for `hyperbox-bin`: `/opt/hyperbox/package.json`). It tells the app that the package manager updates it: the app never updates itself, even with the `updater` feature built in, and About shows the update command. One line of JSON:

```json
{"manager":"pacman","package":"hyperbox-bin","update":"yay -Syu hyperbox-bin"}
```

| Key | Value |
| --- | --- |
| `manager` | The package manager: `pacman`, later `apt`, `dnf`. |
| `package` | The package name. |
| `update` | The command that a person runs to update it, shown as it is. |

A deb or rpm package writes the same file with its own values (for example `{"manager":"apt","package":"hyperbox","update":"sudo apt update && sudo apt install hyperbox"}`). The AppImage and the installer (`install.sh`) write no marker: the AppImage updates itself. The app reads the marker in the update screen (not in this release).

`packaging/aur/PKGBUILD.source` is a draft of a source package `hyperbox` that builds against Arch's Qt 6 on the person's machine. It is not published.

## Discord

The `discord` job posts each published release in the Discord releases channel: the version, the changelog (the release's notes, one line per pull request), the install command and the download links. It runs after `publish`, never in a dry run. A failed post fails only this job: the release stays published.

| Name | Kind | Value |
| --- | --- | --- |
| `DISCORD_RELEASES_WEBHOOK` | secret of the `release` environment | The webhook URL of the releases channel (Discord: channel settings → Integrations → Webhooks). Without it, the job writes a warning and posts nothing. |

By hand (the same script), for example to post a release again:

```sh
packaging/discord-release.py v0.1.41 --dry-run                          # prints the message
DISCORD_RELEASES_WEBHOOK=<url> packaging/discord-release.py v0.1.41     # posts it
```

## macOS

The job `build-macos` runs `packaging/macos/build.sh` on a Mac runner (`macos-15`, Apple silicon; the repo variable `RUNNER_MACOS_ARM64` names another). One cargo build, then:

| File | For |
| --- | --- |
| `Hyperbox-X.Y.Z-macos-arm64.dmg` | The disk image people download: `Hyperbox.app` and a link to Applications, each in a frosted well on the app icon's lilac background (`packaging/macos/dmg/`, drawn by `background.py`; the icon positions are in `settings.py`; `dmgbuild` lays the window out without Finder scripting, so it also works on a headless Mac). The mounted volume shows `hyperbox-volume.icns`. The icons come from `crates/desktop/data/icons/macos/build.py` (on a Mac with Xcode 26 or later; its outputs are committed). The volume icon's drive is a 3D render, `macos/volume/drive.png`, made by `macos/volume/render.py` in Blender (`blender -b --factory-startup -P …/render.py`); it is committed too. |
| `Hyperbox-X.Y.Z-macos-arm64-full.nupkg`, `…-delta.nupkg`, `releases.macos-arm64.json`, `assets.macos-arm64.json` | The app's own updates (Velopack, channel `macos-arm64`): `UpdateMac` in the bundle replaces `Hyperbox.app` when the app quits. |

Steps of `build.sh`: `bundle.py` makes `Hyperbox.app` (Info.plist, the icon, the binary); `macdeployqt` copies Qt, the plugins and the QML modules into it; `vpk pack` adds the updater and makes the packages; the finished app comes out of vpk's portable zip into the DMG. `smoke.sh` checks that the DMG is unsigned or notarized, mounts it, checks the signature, that no library points outside the bundle, that the updater is in place, and that the demo starts and runs for 8 s on the offscreen platform.

**Signing.** The `release` environment holds the certificate as `APPLE_CERTIFICATE_P12` (a base64 `.p12`) and `APPLE_CERTIFICATE_PASSWORD`. The job signs the bundle with it, with the hardened runtime and `packaging/macos/hyperbox.entitlements` (the QML engine's JIT, Qt's frameworks from the bundle). The DMG gets a signature only when it is notarized: macOS checks a signed disk image when the Finder opens it, and refuses one it does not trust ("Not Opened": 0.1.30 shipped a self-signed DMG that no browser download could open). An unsigned DMG is not checked. `smoke.sh` fails a signed DMG that carries no notarization ticket (`stapler validate`; GitHub's runners turn Gatekeeper off, so `spctl` there accepts everything).

- **Now: Hyperbox's self-signed certificate** ("Hyperbox Code Signing", 2026-12-06, valid until 2046). macOS does not trust it, so the first open still needs Open Anyway (docs/install.md). What it gives: every release has the same designated requirement (`certificate root = H"6801c945…"`), so the keychain items, the notification permission and the login item stay with the app after an update. An ad hoc signature is a new identity in each build, and macOS asks for all of them again. The owner keeps the private key and its password outside the repo; a new key is a new identity, and every Mac asks once more.
- **Later: a Developer ID Application certificate** in the same two secrets, with `APPLE_ID`, `APPLE_TEAM_ID` and `APPLE_APP_PASSWORD` (an app-specific password): the job also notarizes the app and the DMG and staples the ticket, and macOS opens the app with no question. The Apple Developer Program is the owner's open point (ADR 0017). The change of certificate changes the identity once.
- **No certificate** (a fork): an ad hoc signature, with a warning in the run.

To make a self-signed certificate (`openssl` on any machine): a key and an X.509 certificate with `keyUsage = critical,digitalSignature`, `extendedKeyUsage = critical,codeSigning` and `basicConstraints = critical,CA:false`, then `openssl pkcs12 -export … -certpbe PBE-SHA1-3DES -keypbe PBE-SHA1-3DES -macalg sha1` (macOS's `security import` reads these algorithms), then `base64 -w0` of the `.p12` into `APPLE_CERTIFICATE_P12`.

**The oldest macOS.** Qt 6.12 runs on macOS 12 and later, but the ICU that the binary links statically comes from Homebrew's `icu4c` bottle, which is built for the macOS of the build machine: the runner's `macos-15` gives macOS 15 and later (`MACOSX_DEPLOYMENT_TARGET` and `LSMinimumSystemVersion` say 15.0). A DMG built on a newer Mac runs only on that macOS and later.

**On a Mac by hand** (the Mac mini, or a laptop): Rust, `brew install icu4c sccache dotnet@10` (and `DOTNET_ROOT=/opt/homebrew/opt/dotnet@10/libexec`; vpk 1.2.161 needs the .NET 10 runtime), Qt 6.12.0 from Qt's builds (`aqt install-qt mac desktop 6.12.0 clang_64 -m qtwebengine qtpdf qtwebchannel qtpositioning qtmultimedia qtshadertools`; Homebrew's qtwebengine does not match its qtdeclarative), `dotnet tool install -g vpk --version 1.2.161`, `python3 -m venv ~/.local/share/hyperbox-tools && ~/.local/share/hyperbox-tools/bin/pip install dmgbuild` and that venv's `bin` on `PATH`, then `QMAKE=~/Qt/6.12.0/macos/bin/qmake HYPERBOX_VERSION=0.0.1-dev packaging/macos/build.sh` (vpk refuses a version below 0.0.1, so the workspace's `0.0.0-dev` placeholder does not work here). The DMG is in `dist/macos/`. A dev build runs without a DMG: `python3 tools/hb.py run` makes the dev app bundle (`target/debug/Hyperbox Devel.app`) and starts it.

Intel Macs: the matrix takes a second entry (`arch: x86_64`, a `macos-15-intel` runner; the channel and the file names follow `uname -m`); off until there is a tester.

## Not in this release

- A screen for updates (Settings › About, "Restart to update"): no artboard yet. The AppImage updates without asking.
- A Windows package.
- Intel Macs.
