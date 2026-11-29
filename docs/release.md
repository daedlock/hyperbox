# Make a Linux release

The release workflow (`.github/workflows/release.yml`, [ADR 0017](adr/0017-distribution-and-updates.md)) makes a release in one run: it sets the version, tags it, builds Hyperbox once for each architecture (x86_64, aarch64), each on a native runner. Each build job runs **one** cargo build in an Ubuntu 22.04 container with Qt 6.12.0 from Qt's own builds (`packaging/appimage/build.sh`). linuxdeploy puts Qt and Qt WebEngine next to the binary in an AppDir, and the job makes all of the architecture's files from that one AppDir:

| File | For |
| --- | --- |
| `Hyperbox-linux-<arch>.AppImage` | Ubuntu, Debian, Fedora, other Linux. Made by `vpk pack` (Velopack). |
| `Hyperbox-X.Y.Z-linux-<arch>-full.nupkg`, `…-delta.nupkg`, `releases.linux-<arch>.json`, `assets.linux-<arch>.json` | The AppImage's updates: the packages and the feed that installed AppImages read. |
| `hyperbox-X.Y.Z-<arch>.tar.gz` | The AUR package `hyperbox-bin`: the same AppDir in `opt/hyperbox`. |

It adds `SHA256SUMS` and publishes the GitHub release with all the files and notes made from the merged pull requests. Installed AppImages see the release when it is published, so they update at once.

## Updates (Velopack)

The feed is the GitHub releases of `daedlock/hyperbox`: the app asks GitHub's API for the latest releases and reads `releases.linux-<arch>.json` from them (`crates/app/src/updater.rs`). Each architecture is a Velopack channel (`linux-x86_64`, `linux-aarch64`). The pack ID `Hyperbox` and the channel names are in every installed AppImage: never change them.

- Before it packs, the build downloads the last published release's full package (`vpk download github`), so `vpk pack` also makes a delta package from it. The first release has no delta.
- The `publish` job uploads this version's AppImages, update packages and feeds, the AUR tarballs and `SHA256SUMS` with `gh release create`. The last release's full package (downloaded for the delta) stays out.
- A pre-release is not in the feed. To take back a bad release, delete it or mark it a pre-release; an AppImage that already updated stays on that version until a newer one comes.
- The tarball has no Velopack files (`usr/bin/UpdateNix`, `usr/bin/sq.version`), so the AUR package never updates itself; the Arch source package (`PKGBUILD.source`) is built without the `updater` feature.

### Test an update before a release

`HYPERBOX_UPDATE_FEED` points the app at another feed: a folder or a URL. Pack two versions into one folder, start the older AppImage with the variable, and quit it:

```sh
HYPERBOX_UPDATE_FEED=/path/to/feed ./Hyperbox-linux-x86_64.AppImage
```


The workflow runs in the repo `daedlock/hyperbox`, where all work happens, so each binary is built from the source that people can see (GPL-3.0).

## Secrets

The values are in the public repo, in the environment `release` (Settings → Environments). Only `main` and tags `v*` may use that environment, and the workflow asks for it only for a release (not for a dry run), so a branch or a pull request never sees them, and a pull request from a fork gets no secrets at all. Nobody can read a secret back, and logs show it as `***`.

| Secret | Value |
| --- | --- |
| `HYPERBOX_GOOGLE_CLIENT_ID` | The client ID of the Google "Desktop app" OAuth client. |
| `HYPERBOX_GOOGLE_CLIENT_SECRET` | Its client secret. Google says that the secret of an installed app is not a secret, but its token endpoint asks for it. |
| `HYPERBOX_MICROSOFT_CLIENT_ID` | The application (client) ID of the Microsoft Entra public client. |
| `HYPERBOX_LOGO_DEV_TOKEN` | Optional: the publishable logo.dev key (`pk_…`) for sender logos. |

None of these is confidential: a client ID is in every sign-in URL, and anyone can read all of them from the binary. They stay out of git so that forks and source builds make their own clients and do not use Hyperbox's quota and consent screen.

`crates/auth/build.rs` and `crates/app/build.rs` read them at build time. A build without them still works: sign-in then reads the environment or `~/.config/hyperbox/*.env` at run time. The environment and those files also come before the built-in client.

## Make the release

1. Open Actions → **Release** → **Run workflow**, on `main`.
2. Choose `bump` (`patch`, `minor` or `major`), or write the exact `version` (for example `0.2.0`; it wins over `bump`). Leave `dry_run` off. Run it.

The run does the rest:

| Job | What it does |
| --- | --- |
| `prepare` | Reads the version in the root `Cargo.toml` (`[workspace.package] version`; every crate uses it), sets the next one, runs `cargo update --workspace` for `Cargo.lock`, commits "Release vX.Y.Z" as `github-actions[bot]`, tags `vX.Y.Z`, and pushes both to `main`. |
| `build (x86_64)`, `build (aarch64)` | Check out that commit and build (see above). |
| `publish` | Makes the GitHub release `vX.Y.Z` (published, not a draft) with all the files and `SHA256SUMS`. |

**Dry run:** run it with `dry_run` on, from any branch. `prepare` makes the commit and the tag but pushes nothing (the build jobs get the commit from the run), the builds use no secrets, and there is no release. The files are the run's artifacts: download them to test an AppImage or the AUR package.

**A tag by hand** also works: push a tag `vX.Y.Z` on a commit whose `Cargo.toml` says `X.Y.Z`. `prepare` then only checks the version.

If a build fails after `prepare` pushed, the commit and the tag stay: use "Re-run failed jobs" when the cause was outside the code (the jobs use the same commit). When the code must change, merge the fix and run the workflow again: the next version replaces the failed one.

**By hand after each release:** update the AUR package (below). An AUR job with an SSH key secret can do this later.

## Runners and caches

The build jobs run on `${{ vars.RUNNER_X64 || 'ubuntu-latest' }}` and `${{ vars.RUNNER_ARM64 || 'ubuntu-22.04-arm' }}`: GitHub's free runners (ARM runners are free in public repos). To use faster runners, set the repo variables (Settings → Secrets and variables → Actions → Variables). For Blacksmith (after its GitHub app is installed), for example:

| Variable | Value |
| --- | --- |
| `RUNNER_X64` | `blacksmith-16vcpu-ubuntu-2404` |
| `RUNNER_ARM64` | `blacksmith-16vcpu-ubuntu-2404-arm` |

The build runs in its own Ubuntu 22.04 container, so the runner's Ubuntu version does not change the files. Remove the variables to go back to GitHub's runners.

Two caches keep a release run from compiling everything again:

- **The build image** (Ubuntu 22.04, Qt, linuxdeploy, vpk; `packaging/appimage/Dockerfile`): `docker/build-push-action` with the GitHub Actions cache (`type=gha`), one scope for each architecture. It builds again only when the Dockerfile changes.
- **Rust dependencies**: `Swatinem/rust-cache`, one key for each architecture. It keeps `~/.cargo` and the dependencies in `target/`, never Hyperbox's own crates, so a value built in from the environment (the sign-in clients) never comes from a cache.

Both caches work on Blacksmith too: Blacksmith serves the GitHub Actions cache from its own storage. Blacksmith's own drop-ins (`useblacksmith/cache`, its Docker layer cache) are optional.

## Build on your machine

```sh
packaging/appimage/docker.sh      # dist/appimage/ and dist/hyperbox-<version>-<arch>.tar.gz, needs Docker
```

It builds for the machine's architecture and reads the same names as the workflow, from the environment or from the project's `.env`.

## AUR

The AUR package needs an AUR account with your SSH key (https://aur.archlinux.org/account). The first time:

```sh
git clone ssh://aur@aur.archlinux.org/hyperbox-bin.git ~/aur/hyperbox-bin
```

For each published release:

```sh
packaging/aur/publish.sh 0.1.0 ~/aur/hyperbox-bin   # sets pkgver and both checksums, commits
cd ~/aur/hyperbox-bin && makepkg -si                 # install it once from the AUR files
git push                                             # publishes on the AUR
```

`hyperbox-bin` installs the release tarball in `/opt/hyperbox`, with its own Qt: an Arch Qt upgrade does not break it. It depends only on the system libraries that the bundled Qt leaves out.

`packaging/aur/PKGBUILD.source` is a draft of a source package `hyperbox` that builds against Arch's Qt 6 on the person's machine. It is not published.

## Not in this release

- A screen for updates (Settings › About, "Restart to update"): no artboard yet. The AppImage updates without asking.
- Windows and macOS packages.
