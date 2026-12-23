# Report a bug

Thank you for your report. This page tells you what to put in it, where Hyperbox keeps its log and crash files, and what to remove from them before you attach them.

Open the report on [GitHub](https://github.com/daedlock/hyperbox/issues/new?template=bug_report.yml), or use **Settings → About → Report a problem**: then the form already has your version, install type and system. Issues are public: everybody can read what you attach.

## What to tell us

- The Hyperbox version. Open **Settings → About**. The first line of the log also shows it.
- How you installed Hyperbox: the AppImage (the install script or a download), the AUR package `hyperbox-bin`, the macOS DMG, the Windows installer, or a source build.
- Your system and its version: your distribution and your desktop (for example, Fedora 43 and GNOME on Wayland), your macOS version, or your Windows version.
- The type of the account: Gmail, Microsoft (Outlook or Microsoft 365), Fastmail, iCloud, Yahoo, Proton Mail (native or through Proton Mail Bridge), or another IMAP server. Do not give the address.
- The steps that cause the problem, what you expected, and what Hyperbox did.

## Where the files are

Each profile has its own folder. The release app (the AppImage, the AUR package, the macOS app, the Windows app, a release build) and a debug build (the Devel profile) never share files.

| Profile | Folder |
| --- | --- |
| Release app | `~/.hyperbox/logs/` (on Windows: `%USERPROFILE%\.hyperbox\logs\`) |
| Debug build (Devel profile) | `~/.hyperbox-devel/logs/` |
| `HYPERBOX_HOME` is set | `$HYPERBOX_HOME/logs/` |

The folder holds these files:

- `hyperbox.log`: the log of the current and the last starts. At 1 MiB it becomes `hyperbox.log.1`, and Hyperbox keeps 3 old files (`hyperbox.log.1` to `hyperbox.log.3`).
- `crash-<date>-<time>.txt`: one crash report for each panic, with the message, the place in the code, a backtrace, the version and your system. Hyperbox keeps the 5 newest reports. When Hyperbox stopped suddenly, attach the newest report.
- `hang-<date>-<time>.txt`: one hang report each time the window did not answer for 5 seconds, with the version, your system, the stack of the window's thread and the state of each thread. When the window answers again, the report says after how long. Hyperbox keeps the 5 newest reports. When Hyperbox froze, attach the newest report.
- `native-<number>.txt`: the stack of a crash in the C++ parts (Qt), when Hyperbox ended with a signal such as a segmentation fault (on Windows: an unhandled exception). The log at the next start shows it frame by frame. When Hyperbox stopped suddenly and no `crash-` report is new, attach the newest one.
- The `.stack` and `modules-<number>.txt` files hold the same stacks as addresses and the list of loaded libraries; they hold no mail data.

The log also has the messages of Qt, of the QML user interface and of the mail reader's web engine (their lines show `qt:`).

Hyperbox also writes each log line to stderr. On Linux, when your desktop starts Hyperbox, these lines go to the journal: `journalctl --user -b | grep -i hyperbox`.

## Get more detail

The `RUST_LOG` environment variable sets how much Hyperbox logs. The default is `info`.

1. Quit Hyperbox fully: press Ctrl+Q, or use **Quit Hyperbox** in the tray menu. Closing the window is not sufficient, because Hyperbox continues to run in the background, and a new start only opens the running copy.
2. Start Hyperbox from a terminal with more logging:

   ```sh
   RUST_LOG=debug hyperbox
   ```

   For the AppImage, use the path of the file, for example `RUST_LOG=debug ~/Applications/Hyperbox.AppImage`. On Windows, in PowerShell: `$env:RUST_LOG="debug"; & "$env:LOCALAPPDATA\Hyperbox\current\hyperbox.exe"`. For a source build, use `RUST_LOG=debug python3 tools/hb.py run`.
3. Do the steps that cause the problem again.
4. Quit Hyperbox and attach `hyperbox.log`.

To get more detail from one part only, give its crate, for example `RUST_LOG=info,hyperbox_sync=debug`. `RUST_LOG=info,qt=debug` adds Qt's debug lines. `HYPERBOX_DEBUG_NOTIFY=1` logs each decision about desktop notifications.

## Remove personal data first

Before Hyperbox writes a line, it removes mail addresses, the path and query of web addresses, passwords and tokens after their names, long server ids, and your home folder (it shows `~`). This does not find everything. Read each file before you attach it, and remove:

- names of people, and the names of your folders, labels and calendars;
- subjects or parts of messages, if an error shows them;
- the name of your company's mail server, if you do not want to show it;
- anything else that you do not want to make public.

Replace a removed value with a word such as `<removed>`, so that we can see that a value was there.
