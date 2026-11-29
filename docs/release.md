# Make a Linux release

The release workflow (`.github/workflows/release.yml`, [ADR 0017](adr/0017-distribution-and-updates.md)) builds two files from a tag `vX.Y.Z`:

| File | Built in | For |
| --- | --- | --- |
| `Hyperbox-X.Y.Z-x86_64.AppImage` | Ubuntu 22.04 container with Qt 6.12.0 from Qt's own builds (`packaging/appimage/`) | Ubuntu, Debian, Fedora, other Linux |
| `hyperbox-X.Y.Z-x86_64.tar.gz` | Arch Linux container with Arch's Qt 6 (`packaging/aur/tarball.sh`) | The AUR package `hyperbox-bin` |

It adds `SHA256SUMS` and makes a **draft** release. You publish the draft.

The workflow runs in the repo `daedlock/hyperbox`, where all work happens, so each binary is built from the source that people can see (GPL-3.0).

## Secrets

The values are in the public repo, in the environment `release` (Settings → Environments). Only a tag `v*` may use that environment, so a branch or a pull request never sees them, and a pull request from a fork gets no secrets at all. Nobody can read a secret back, and logs show it as `***`.

| Secret | Value |
| --- | --- |
| `HYPERBOX_GOOGLE_CLIENT_ID` | The client ID of the Google "Desktop app" OAuth client. |
| `HYPERBOX_GOOGLE_CLIENT_SECRET` | Its client secret. Google says that the secret of an installed app is not a secret, but its token endpoint asks for it. |
| `HYPERBOX_MICROSOFT_CLIENT_ID` | The application (client) ID of the Microsoft Entra public client. |
| `HYPERBOX_LOGO_DEV_TOKEN` | Optional: the publishable logo.dev key (`pk_…`) for sender logos. |

None of these is confidential: a client ID is in every sign-in URL, and anyone can read all of them from the binary. They stay out of git so that forks and source builds make their own clients and do not use Hyperbox's quota and consent screen.

`crates/auth/build.rs` and `crates/app/build.rs` read them at build time. A build without them still works: sign-in then reads the environment or `~/.config/hyperbox/*.env` at run time. The environment and those files also come before the built-in client.

## Make the release

1. Set the version in the root `Cargo.toml` (`[workspace.package] version`) and merge it to `main`.
2. Tag that `main` and push the tag:

   ```sh
   git fetch origin && git tag -a v0.1.0 -m "Hyperbox 0.1.0" origin/main
   git push origin v0.1.0
   ```

3. When the run is green, open the draft release, check the notes, and publish it.
4. Update the AUR package (below).

To build the files without a release, run the workflow by hand (Actions → Release → Run workflow). The files are the run's artifacts.

## Build on your machine

```sh
packaging/appimage/docker.sh      # dist/Hyperbox-<version>-x86_64.AppImage, needs Docker
packaging/aur/tarball.sh          # dist/hyperbox-<version>-x86_64.tar.gz, on Arch Linux
```

Both read the same names as the workflow, from the environment or from the project's `.env`.

## AUR

The AUR package needs an AUR account with your SSH key (https://aur.archlinux.org/account). The first time:

```sh
git clone ssh://aur@aur.archlinux.org/hyperbox-bin.git ~/aur/hyperbox-bin
```

For each published release:

```sh
packaging/aur/publish.sh 0.1.0 ~/aur/hyperbox-bin   # sets pkgver and the checksum, commits
cd ~/aur/hyperbox-bin && makepkg -si                 # install it once from the AUR files
git push                                             # publishes on the AUR
```

`hyperbox-bin` uses Arch's Qt. The compiled QML can use Qt's private API, so a new Qt minor version on Arch (6.13) can need a binary built against it: make a new release when Arch moves to a new Qt minor version.

## Not in this release

- The Velopack updater (a later slice). The AppImage does not update itself yet: a person downloads the new file.
- Windows and macOS packages.
