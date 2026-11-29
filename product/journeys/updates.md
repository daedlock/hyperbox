# Journey spec: updates

Task: the update UI for the Velopack updater (docs/adr/0017, `crates/app/src/updater.rs`). Written 2026-11-29. Status: design, for the owner's approval.
Artboard: **Updates** on the Hyperbox Screens canvas (lever `state`, lever `theme`; the default view shows every state, dark and light side by side, and the motion strips). Where this file and the artboard differ, the artboard wins. UI copy in quotes; glossary words lowercase. The versions in this file are examples: 0.1.0 is installed, 0.2.0 is new.
Settings › About replaces the More › About modal of the old board About.dc.html (deprecated).

## Who and goal

A person who keeps Hyperbox open all day and never thinks about versions. **Goal:** always run the newest Hyperbox, without a prompt, a wait or lost work. A second person (the curious one, or one who reports a bug) wants to see the version, check now, and read what changed.

The engine (docs/adr/0017): a worker thread checks the GitHub release feed at start and every 6 hours, downloads the update in the background (delta or full), and the update installs when Hyperbox quits. Only AppImage installs update themselves; package and source builds never do.

## How Hyperbox knows how it was installed

At start, Hyperbox picks one install kind. The first rule that matches wins:

0. **Updater compiled out → no updater.** The cargo feature `updater` is off, or `HYPERBOX_DISABLE_AUTOUPDATE=1` was set at build time (`option_env!`, as Telegram's `TDESKTOP_DISABLE_AUTOUPDATE`): no Velopack code runs. The install is then a package (rule 1 or 2) or a source build (rule 4); never an AppImage.
1. **Build-time explanation → package.** A distro that builds Hyperbox from source sets `HYPERBOX_UPDATE_EXPLANATION` when it builds (read with `option_env!`, as Zed's `ZED_UPDATE_EXPLANATION`). Example: "Update Hyperbox with your package manager: sudo dnf upgrade hyperbox". The updater is then off, also when the `updater` feature is compiled in. About shows the package states with this text in place of the command field (see P2).
2. **Package marker → package.** The file `/opt/hyperbox/package.json` exists **and the running program is inside `/opt/hyperbox/`** (`current_exe()`, canonicalized; an AppImage or a source build on a computer that also has `hyperbox-bin` is not a package). Example: `{"manager": "pacman", "label": "AUR", "source": "the AUR", "update": "yay -Syu hyperbox-bin", "version": "0.1.0"}` (the AUR package `hyperbox-bin` writes it; deb and rpm packages later). `label` is the Version tag, `source` names it in the description ("Installed from the AUR."), `update` is the exact command About shows, `version` is the installed package version (P4). The updater is off.
3. **Velopack context → AppImage.** `usr/bin/UpdateNix`, `usr/bin/sq.version` and `$APPIMAGE` exist (docs/adr/0017). The updater runs.
4. **Neither → source build.** No checks, no updater.

A package install (1 or 2) never downloads and never self-updates. It shows "Restart to update" only in P4, after the package manager has replaced the files. It may still check the release feed (the "Check for new versions" switch) to say that a newer version exists.

## Principles

1. **Calm.** An update is never urgent: it installs at the next quit by itself. So Hyperbox never opens a dialog, a banner or a toast to say an update is ready, and never interrupts compose.
2. **One quiet mark, one place to act.** When an update is ready, a dot shows on the rail's More button (the new-mail dot of the account marks). More holds "Restart to update" next to "Quit". Settings › About is the home of updates.
3. **Quiet failures.** A check or a download that fails in the background shows nothing and tries again. A failure shows where the person acted (they pressed "Check for updates" or "Restart to update").
4. **No dead controls** (`settings.md` rule 3). A control shows only where it can act: a package install shows no "Install updates automatically" and no restart; a source build shows no check at all.
5. **Nothing moves.** A state change in the Updates row never moves the rows below it.

## Two settings (AppImage installs)

Settings › About shows two switches under the Updates row (kit SettingRow + Switch). Both are on by default.

| Setting | On | Off |
| --- | --- | --- |
| "Check for new versions" — "Asks GitHub every few hours. When this is off, Hyperbox checks only when you press “Check for updates”." | the worker checks at start and every 6 hours | no network check at all; "Check for updates" still works by hand (U14) |
| "Install updates automatically" — "Downloads new versions in the background. They install when you quit. When this is off, Hyperbox shows the new version and waits for you." | a found update downloads in the background (U4 → U5) | a found update shows as U15 "Hyperbox 0.2.0 is available" with the primary "Update now"; "Update now" downloads (U4), then U5 offers the restart |

- Package installs show only "Check for new versions". Source builds show neither (no dead controls).
- Both switches are disabled while a check runs (U3; the kit Switch's `duration-fast` 90 ms change, and U3 lasts at least 600 ms, so it never flashes), and come back when it answers.
- Turning "Install updates automatically" off during a download stops the download and shows U15. Turning it on in U15 starts the download.
- What a switch does to the status (the focus always stays on the switch):
  - "Check for new versions" on, from U14 or P3: a silent check starts at once; U14/P3 stays until it answers, then U1/U9 (M2c) or U4/U15/P2 (M2).
  - "Check for new versions" off while an update is known (U4, U5, U15, P2, P4): the status keeps the update. U14/P3 shows only when no update is known (M2c).
  - "Install updates automatically" on in U15: the download starts (U15 → U4, M2; the dot leaves, M1x). Off during U4: the download stops and U15 shows (M2; the dot comes back, M1).
  - After "Update now" with the switch off, the download runs; turning the switch on then changes nothing.
  - Off in U5 (already downloaded): the update does not install at quit; the caption becomes "It installs when you press Restart to update." On again: the normal caption. A U5 reached through "Update now" still installs at quit (the person asked for it). Velopack's install at quit follows this.
- Both switches are also disabled in U6 (restarting).
- Focus and states: the kit Switch (on, off, hover, pressed, focus ring for keyboard focus, disabled). Space toggles. A change applies at once, with no toast (`settings.md` rule 2).

## Package installs (P states)

| # | State | About, Updates row | Artboard state |
| --- | --- | --- | --- |
| P1 | Up to date | description "Installed from the AUR. Your package manager updates Hyperbox." (from the marker's `source`; a distro build: "Packaged by your distribution. Your package manager updates Hyperbox."); ✓ "Hyperbox is up to date" · "Checked 12 min ago" · [Check for updates] | `package-current` |
| P2 | Newer version exists | ● "Hyperbox 0.2.0 is available" · "Update it with your package manager:" · in the slot, the kit CopyField box with the command from the marker (`yay -Syu hyperbox-bin`, Geist Mono) and its "Copy" button (→ "Copied" with a check, kit CopyField), then the link "What's new in 0.2.0". With a build-time explanation, the caption is that text and there is no command field. With a marker that has no `update`, the caption is "Update it with your package manager." | `package-available`, `package-copied`, `package-explained` (the explanation: the caption is that text; it wraps (`Text.WordWrap`, 440 px measure) and is never cut off; the row grows with it. A text longer than 3 lines is a packaging bug: docs/release.md asks packagers to keep it short, which is fine because the state is static; the slot holds only "What's new in 0.2.0"; the Updates description is "Packaged by your distribution. Your package manager updates Hyperbox."; Version "0.1.0 · distribution package") |
| P3 | Checks off | ⓘ "Automatic checks are off" · "Last checked 3 days ago" · [Check for updates] | `package-check-off` |
| P4 | The package manager installed a newer version (the marker's `version` is newer than the running copy; read when the window gets focus, when About opens and on the 6-hour timer) | dot on More, More › "Restart to update", palette "Restart to update" (a restart finishes it, so the dot rule holds); About: ● "Hyperbox 0.2.0 is installed" · "Restart Hyperbox to use it." · [Restart to update] (the normal quit path, then start) | `package-installed` |

**No dot and no toast for P2 (decision; the council agreed in r5).** The dot means "Hyperbox can finish this for you": its menu item restarts or downloads. For a package install there is no in-app action: the update happens in a terminal, usually as part of a whole-system upgrade (`yay -Syu`) that the person runs anyway and that updates Hyperbox with everything else. A dot with nothing to click behind it, or a toast about work Hyperbox cannot do, is nagging. So P2 shows only in Settings › About, and the palette's "Check for updates" (which opens About) leads there.

The Version row shows the install kind: "0.1.0 · stable" (AppImage), "0.1.0 · AUR" (package), "0.1.0 · source build".

## Where "ready" lives (decision, with reasons)

| Place | Shows | Why |
| --- | --- | --- |
| Rail › More button | a dot in the button's top-right corner (5 px from the edges): the 8 px fg dot on a 2 px ring of the button's own fill, the part of the account marks' new-mail dot (S9) | Always visible, never moves the layout, no accent spend. More is the menu with Quit, so the dot leads to the restart. |
| More menu | "Restart to update" (icon `download`, meta "0.2.0") above "Quit", in one group | The action sits where lifecycle actions already are. One click. |
| Settings › About | "Hyperbox 0.2.0 is ready", primary button "Restart to update", link "What's new in 0.2.0" | The full story for the person who looks. |
| Tray menu | "Restart to update" above "Quit Hyperbox" (text only: the desktop draws the tray menu) | The window may be closed (Hyperbox runs in the background). |
| Command palette | "Restart to update" | Keyboard path. |

Not used: a toast (toasts confirm what the person just did; an update is not that), a banner (it takes a row from the mail list for something that is not urgent), a modal (interrupts), a badge with a number (an update is not a count), the accent color (reserved for unread and focus). References: VS Code (a badge on its Manage gear plus "Restart to Update" in that menu), Zed ("Restart to update" in the title bar), Linear (a notice at the bottom of the sidebar). Hyperbox is quieter than each: a dot only. Hyperbox is also safer than Zed, where a restart to update once lost an unsaved file (zed discussion #30665): a restart here saves drafts and asks about the Outbox first.

**Icons:** one command, one icon. "Check for updates" is `refresh` (as "Check again" on the AI page). "Update now" and "Restart to update" are the two steps of one command (get the new version) and share `download` in the menu and the palette; they never show at the same time. The primary buttons in About have no icon, as the primary buttons of dialogs.

## States

The updater state (one value at a time): `unsupported`, `idle`, `checking`, `downloading`, `ready`, `failed`. Plus `offline` (from the network monitor) and `updated` (first start in a new version).

The Updates row has two fixed parts: a status (an icon and two lines) and one 32 px slot under it that holds the button, the buttons, or the progress line. So the row never changes height. "What's new" always shows the installed version; it never changes while the page is open.

| # | State | Seen in the inbox | Settings › About, Updates row | Artboard state |
| --- | --- | --- | --- | --- |
| U1 | No update (idle) | nothing | ✓ "Hyperbox is up to date" · "Checked 12 min ago" · [Check for updates] | `about` |
| U2 | Checking, automatic | nothing | as U1 | — |
| U3 | Checking, the person asked | nothing | the status stays; [Check for updates] shows the kit busy spinner (one spinner only; reduced motion: the text "Checking…") | `checking` |
| U4 | Downloading | nothing | ↓ "Downloading Hyperbox 0.2.0" · "4.2 of 11.8 MB" · the progress line in the slot · no button. Drawn after a check found it, with the focus on the status. | `downloading` |
| U4+U12 | Downloading, then offline | nothing | as U4, paused: the filled part of the line turns `fg-subtle` (the accent comes back when the download continues); caption "4.2 of 11.8 MB · continues when you're back online" | `downloading-offline` |
| U5 | Ready | dot on More | ● "Hyperbox 0.2.0 is ready" · "It installs when you quit. Restart now to use it." · [Restart to update] (primary) and the link "What's new in 0.2.0" (the release page in the browser) | `ready`, `ready-focus` (after a check: focus on Restart), `ready-rail`, `ready-menu`, `palette` |
| U6 | Restarting | — | ● "Restarting Hyperbox" · "Opens again in a few seconds." · [Restart to update] busy (spinner; reduced motion: "Restarting…"); both switches disabled | `restarting` |
| U7 | Restart with mail in the Outbox | — | the quit dialog (C16, `compose.md`) with restart copy, focus on Cancel | `restart-outbox` |
| U8 | Updated (first start in the new version) | toast ✓ "Hyperbox is updated to 0.2.0" [What's new] | "What's new" shows 0.2.0 | `updated` |
| U9 | Failed, automatic | nothing | ⓘ "Up to date as of yesterday" (the day follows Relative timestamps) · "The last check didn't finish. Hyperbox tries again at 18:40." · [Check for updates]. Never "up to date" after a check that failed. | `failed-auto` |
| U10 | Failed, the person asked | nothing | ⚠ (warning) "Couldn't check for updates" · "GitHub didn't answer. Hyperbox tries again at 18:40." · [Check again] | `failed` |
| U11 | Update did not install after "Restart to update" | error toast "Hyperbox 0.2.0 didn't install" [Details]; the dot stays | ⚠ (danger) "Hyperbox 0.2.0 didn't install" · "Hyperbox keeps 0.1.0 for now and tries again when you quit." After a second failure of the same version, the link "Report a problem" shows next to "What's new in 0.2.0". · [Restart to update] | `install-failed`, `install-failed-about` |
| U12 | Offline | nothing | wifi-off "You're offline" · "Hyperbox checks when you're back online." · [Check for updates] disabled | `offline` |
| U14 | "Check for new versions" off (AppImage) | nothing | ⓘ "Automatic checks are off" · "Last checked 3 days ago" (follows Relative timestamps) · [Check for updates] | `check-off` |
| U15 | "Install updates automatically" off, an update was found | dot on More (tooltip "More · update available"); More › "Update now" (icon `download`, meta "0.2.0") and the palette's "Update now" open About, start the download and put the focus on the status; the tray shows "Update now" above Quit | ● "Hyperbox 0.2.0 is available" · "Released 28 November 2026 · 11.8 MB to download" · [Update now] (primary) and "What's new in 0.2.0". "Update now": U4 with the focus on the status, then U5 | `available`, `available-focus` (after a check, Details or the palette: focus on "Update now"), `available-menu`, `palette-available` |
| S1 | Source build | nothing | description "Hyperbox can't update this copy itself."; no switches; ⓘ "This copy was built from source" · "Update it with `git pull` and a new build." (`git pull` in Geist Mono) · no slot | `source` |

**Offline wins only over** U1, U9 and U10 (it becomes U12). U5, U6 and U11 ignore offline: the update is already on disk. U4 keeps its line, with the offline caption.

A failed download (U4 to failed) is automatic: it shows as U9 and starts again at the next check. A failure of the update when Hyperbox quits by itself (not "Restart to update") shows nothing: the update tries again at the next quit.

## Steps

### Automatic (most people)
1. Hyperbox starts; 10 s later the worker checks the feed (U2, silent).
2. An update exists: the download runs in the background (U4, silent outside About).
3. The download ends: U5. The dot appears on More (pop-in, M1). Nothing else changes.
4. The person keeps working. Days may pass. The dot stays.
5. The person quits (Ctrl Q, More › Quit, tray › Quit Hyperbox): the update installs after the window closes. Next start: U8.
6. Or the person opens More: "Restart to update" is the first item of the last group. A click: U6, Hyperbox quits, installs and opens again. U8.

### The person asks (Settings › About)
1. Settings › About (Ctrl , then "About"; or the palette "Check for updates", which opens About and starts the check).
2. "Check for updates": U3 (at least 600 ms of spinner, so the answer does not flash), then U1 ("Checked just now", M2b), U4 (M2) or U10.
3. U4 runs on the page; at its end the row becomes U5 in place (M3).
4. "Restart to update": U6.

### Restart, the details
- "Restart to update" acts as Quit (`compose.md` C16), then starts the new version:
  - The Outbox holds mail: the quit dialog with restart copy (U7): title "1 message is waiting to be sent"; body "If you restart now, it is sent when Hyperbox opens again."; buttons "Restart anyway" (left), "Cancel" (focus), "Send now and restart" (primary). Offline variant as C16.
  - An open compose sheet: its draft is saved (as on Quit) and opens again after the restart.
  - Hyperbox started hidden (from the tray): it starts hidden again.
- After the restart, the toast of U8 shows once per version, when the window is shown and no compose sheet is open. It closes after the kit toast time.

## Copy

| Where | Copy |
| --- | --- |
| Settings nav | "About" (last item). No mark: the rail dot is the one mark. |
| About lede | "The version of Hyperbox on this computer, and how it stays up to date." (every install kind) |
| Updates row | title "Updates"; description: AppImage "Installed as an AppImage. Updates come from GitHub releases."; package "Installed from the AUR. Your package manager updates Hyperbox." (marker `source`) or "Packaged by your distribution. Your package manager updates Hyperbox."; source "Hyperbox can't update this copy itself." |
| Switch rows | "Check for new versions" — "Asks GitHub every few hours. When this is off, Hyperbox checks only when you press “Check for updates”." (the three words joined with no-break spaces); "Install updates automatically" — "Downloads new versions in the background. They install when you quit. When this is off, Hyperbox shows the new version and waits for you." |
| U15 | "Hyperbox 0.2.0 is available" · "Released 28 November 2026 · 11.8 MB to download" · "Update now" |
| P states | P1 as U1; P2 "Hyperbox 0.2.0 is available" · "Update it with your package manager:" · the command and "Copy" / "Copied"; P3 as U14; P4 "Hyperbox 0.2.0 is installed" · "Restart Hyperbox to use it." |
| What's new row | title "What's new"; description "Hyperbox 0.1.0 · 29 November 2026" (the installed version); 3–5 lines from the release notes (the first bullet lines of the GitHub release); link "All release notes" (the releases page in the browser) |
| Version row | title "Version"; description "Give this number when you report a problem."; value "0.1.0 · stable" / "· AUR" (marker `label`) / "· distribution package" / "· source build"; button "Copy version" copies "Hyperbox 0.1.0 (AppImage)" (or "(AUR)", "(distribution package)", "(source build)") and swaps in place to ✓ "Copied" (`version-copied`). |
| Copy feedback (both copy buttons) | the kit CopyField swap: icon `copy` → `check`, label → "Copied", for `duration-copied` 1500 ms, then back; the button keeps its width and its icon stays in place ("Copied" stays left-aligned in "Copy version" ≈118 px; the command's "Copy" the kit 92 px); the focus stays on it; the accessible name says "Copied" while it shows; no toast. A button inside the command field is 24 px high, so its focus ring sits inside the field's border. |
| Source row | title "Source code"; description "Free software under the GNU General Public License, version 3 or later."; links "github.com/daedlock/hyperbox", "Report a problem" |
| More menu | "Restart to update" (U5, U11, P4) or "Update now" (U15), meta "0.2.0" |
| More tooltip | "More · update ready" (U5, U11, P4) / "More · update available" (U15); accessible names "More, update ready" / "More, update available" |
| Toast U8 | "Hyperbox is updated to 0.2.0" · action "What's new" |
| Toast U11 | "Hyperbox 0.2.0 didn't install" · action "Details" |
| Palette | group "Actions". "Restart to update", hint "Hyperbox 0.2.0 is ready" (U5, U11, P4). "Update now", hint "Hyperbox 0.2.0 is available" (U15). "Check for updates", hint "Opens Settings › About" (U1, U9, U10, U14, P1, P2, P3; not U3–U6, U11, U12, U15, P4, S1). |

Every version number and size is in tabular figures. No sentence period follows a version number directly. "Checked …" follows the Relative timestamps setting ("Checked 12 min ago" or "Checked today at 09:41").

## Keyboard and focus

- Settings › About focus order: the nav item "About" → the slot's controls ("Check for updates"; or "Update now" / "Restart to update" then "What's new in 0.2.0"; or the command's "Copy" then "What's new in 0.2.0") → "Check for new versions" → "Install updates automatically" → "All release notes" → "Copy version" → "github.com/daedlock/hyperbox" → "Report a problem". Package installs have only the first switch; source builds none.
- After a check that ends in U15, the focus moves to "Update now"; in P2, to "Copy" (or to "What's new in 0.2.0" when there is no command); in P4, to "Restart to update". More › "Update now" and the palette's "Update now" open About with the focus on the status (no Tab stop), as after the button.
- The status is a polite live region (`Accessible.role: StatusBar`): a screen reader hears each new status.
- "Check for updates" keeps the focus while busy. If the answer is U1 or U10, the focus stays on the button (U10: it is now "Check again"). If the answer is U4, the button goes away: the focus moves to the status, which takes focus but is not in the Tab order (`activeFocusOnTab: false`). The kit focus ring shows only for keyboard focus (after a mouse click the focus moves with no ring) and hugs the status content (6 px left of the icon to 8 px past the longer line). When U4 becomes U5 and the focus is still on the status, it moves to "Restart to update".
- After "Copy version" with the keyboard, the focus stays on "Copy version".
- U12: "Check for updates" is disabled; the caption says why (a disabled control gets no tooltip).
- More menu: opened with the mouse, no item is current; opened with the keyboard (Enter or Space on More), the first item is current, as every kit menu. The board shows the keyboard path at "Restart to update". Enter acts. Esc closes the menu, focus back to More.
- U7 dialog: focus on Cancel; Esc = Cancel (C16).
- Toasts: as the kit Toast. "What's new" (U8) opens Settings › About with the focus on the "What's new" row's link; "Details" (U11) opens Settings › About with the focus on "Restart to update".
- Palette: "Check for updates" and "Restart to update" as above. The `?` sheet gets no new row: these commands have no key, and the sheet lists keys only. **Open question for the owner:** give "Check for updates" a key? Proposal: no.

## States of the controls

Kit controls only: `Button`, `TextLink`, `MenuItem`, `Toast`, `ProgressLine`, `Spinner`, `Dialog`, `SettingRow`, `SettingsNav`, `Switch`, `CopyField`, the rail's `RailButton` and its dot. The page has one primary button at most: "Update now" (U15) or "Restart to update" (U5, U6, U11, P4). Warning color for a passing problem (U10); danger color for an update that did not install (U11), in the toast and in About.

## Motion (design-system motion tokens, each × motion-scale)

| # | What | Motion | Reduced motion |
| --- | --- | --- | --- |
| M1 | The More dot (U5, U15, P4) | scale 0 → 1, `duration-pop` 160 ms, `ease-enter` (as S9); once, when the state starts. It never pulses. Its 2 px ring always takes the button's fill (rest: `navGround`; hover, pressed, open: that fill). | fade over `duration-exit` 100 ms |
| M1x | The dot leaves (U15 → U4) | opacity 1 → 0 and scale 1 → 0.6, `duration-exit` 100 ms, `ease-exit`, with the M2 out part; off during U4, back with M1 at U5 | opacity only, 100 ms |
| M2 | A check finds an update (U3 → U4); U15 ↔ U4 ("Update now", the switch) | out, then in: the busy button and the old status fade out over `duration-exit` 100 ms `ease-exit`; then the new status and the progress line fade in over `duration-base` 140 ms `ease-standard`. Two texts never overlap. | same (fades only) |
| M2c | "Check for new versions" changes the status (U1/U9 ↔ U14) | only the status (icon, title, caption): out 100 ms, then in 140 ms; the button and its frame stay still | same |
| M2b | A check finds nothing (U3 → U1) | only what changes fades: the caption, and the button's content (the spinner out, then the icon and label in): out 100 ms, then in 140 ms. The icon, the title, the button frame and its focus ring stay still. In QML: animate the caption Label and the Button's contentItem only. | same |
| M3 | The download ends (U4 → U5) | the line fills from the last step to 100 % (`duration-base`, `ease-standard`), holds 200 ms, then the line and the old status fade out (`duration-exit`, `ease-exit`), then the ready status, "Restart to update" and "What's new in 0.2.0" fade in (`duration-base`, `ease-standard`); if the focus was on the status, the ring of "Restart to update" fades in with it | the line jumps to 100 %, holds 200 ms, then the same fades |
| M4 | Progress | width follows the bytes, `duration-base` `ease-standard` per step, never backwards | steps without motion |
| M5 | Buttons busy | the kit Button loading swap (spinner `duration-spin` 800 ms linear); the button keeps its width | the kit Button's `loadingLabel` text "Checking…" / "Restarting…", same width |
| M6 | Toasts (U8, U11) | the kit Toast: opacity and 8 px up over `duration-toast` 160 ms `ease-enter`; exit: opacity over `duration-exit` `ease-exit` | fade only |
| M7 | More menu, U7 dialog | the kit Menu and Dialog motion | as the kit |
| M8 | Switches; Copy → Copied | the kit Switch (thumb and fill, `duration-base`; disabled `duration-fast`); the kit CopyField swap (instant in, back after `duration-copied`) | as the kit |

Nothing moves while Hyperbox is idle.

## Success

- People run the newest version: 80 % of AppImage installs run the latest release within 7 days of it.
- No one sees a prompt they did not ask for: zero modal or toast for U2–U5, U9.
- Zero restarts that lose a draft or an Outbox message.
- Install failures under 1 % of "Restart to update" per release.
- A person who looks finds the version and "Check for updates" in Settings › About in one step from Settings.

## Out of scope

Channels other than stable (the version row says "stable" for the day a beta exists), forced or security updates, update size settings, Windows and macOS packages (the same UI applies when they come).

## Build notes (phase 2)

- Packager controls, all build-time (documented in docs/release.md, "For distribution packagers"): the cargo feature `updater` (off: no Velopack code); `HYPERBOX_DISABLE_AUTOUPDATE=1` (same effect, for builds with default features); `HYPERBOX_UPDATE_EXPLANATION="text"` (updater off, About shows the text in the package state). No runtime override.
- Install kind, in this order: updater compiled out or disabled → no AppImage; `option_env!("HYPERBOX_UPDATE_EXPLANATION")` → package; `/opt/hyperbox/package.json` with `current_exe()` inside `/opt/hyperbox/` → package (a parse error counts as a marker without `update`); the Velopack context → AppImage; else source.
- Package installs check the release feed (one request, the 6-hour timer, the "Check for new versions" switch) but never download; P4 compares the marker's `version` with the running version.
- The two switches persist in the app's settings (`~/.config/Hyperbox/Hyperbox.conf`, category `updates`): `checkAutomatically`, `installAutomatically`, both true by default.
- The bridge the QML needs: install kind, explanation or command, state (U1–U15, P1–P4), progress, last check time, versions, release notes, `checkNow()`, `downloadNow()`, `restartToUpdate()`, and the two settings. A restart uses Velopack's apply with restart on.
- P4: `restartToUpdate()` runs the normal quit path, then starts the canonical `current_exe()` again (no Velopack). P4 reads the local marker also when "Check for new versions" is off (it needs no network).
- Tests: an AppImage on a computer with `/opt/hyperbox/package.json` is still an AppImage; the order of the rules; a marker without `update`.
- The packaging change adds `/opt/hyperbox/package.json` to `hyperbox-bin`.

## Open questions for the owner

1. The AUR package updates a few minutes after the GitHub release, so P2 can show before `yay` sees the new version. Should a package install wait (for example 1 day after the release) before it shows P2?
2. Distro builds can be weeks behind GitHub. For a build with `HYPERBOX_UPDATE_EXPLANATION`, should "Check for new versions" be off by default?
3. A key for "Check for updates"? Proposal: no.

