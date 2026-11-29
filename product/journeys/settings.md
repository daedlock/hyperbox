# Journey spec: settings (Accounts and Appearance)

Task: HB-065 (with the Notifications rows for HB-067). Milestone M4. Status: review; updated 2026-11-12 to match the HB-091 artboards (main at e425df6: Settings, Accounts, AccountsSix, AccountPage, RemoveAccount) and `product/decisions.md`.
Source journeys: `product/journeys.md` J9. UI copy in quotes, glossary words lowercase. Where this file and a published artboard differ, the artboard wins.

## Who and goal

A person with several accounts wants to add, name, color and remove them, choose how much mail stays on this computer, and set how Hyperbox looks. **Goal:** every change applies at once, with no Save button, and nothing is removed by mistake.

## Rules

1. Settings open with Ctrl , or the sidebar "Settings" (`sidebar.md` S13). Nav: "Appearance", "Accounts", "Notifications", and "Calendar" when the calendar is built.
2. Changes apply at once and are kept between runs. A save shows no toast.
3. A setting that the engine cannot honor is not shown (no dead controls).
4. Removing an account asks first and says what is lost.
5. An account's color is set only on its account page (S2). Appearance has no account colors.

## Appearance (artboard Settings)

| Row | Control | Values (default first) | Description copy |
| --- | --- | --- | --- |
| Theme | Segmented | "System", "Dark", "Light" | "System follows your desktop: light or dark, and its Material You colors." |
| Accent | Switch | "Use my desktop’s accent color" (on with System) | "Used for unread marks, focus and links. Never for buttons." Note: "Following your wallpaper." / "Off: Hyperbox indigo." |
| Density | Segmented | "Compact", "Comfortable" | "Compact fits more threads. Comfortable shows the subject on a second line." |
| Quiet mode | Switch | on | "Mail from people stays bright. Receipts, notifications and mailing lists are dimmed." |
| Dim read threads | Switch | On by default | “Dim text, avatars and icons in threads you have read.” |
| Motion | Segmented | "System", "Full", "Reduced" | "System follows your desktop’s animation setting. Reduced keeps fades and stops movement." |
| Match HTML mail to the theme | Switch | On by default | “Use theme colors for formatted mail. Photos and logos keep their colors.” Applies to open messages immediately. |

## Accounts

### S1. Accounts list (artboard Accounts)
- One AccountRow per account: mark, name, address, health (`triage.md`: "Synced just now", "Syncing…", "Sign-in expired" with "Sign in again", "Not reachable since 09:41", "Certificate not valid"). A click opens S2.
- Button "Add account" (`plus`): the add flow (`first-run-imap.md`) inside Settings; "Back" returns here.
- Global rows below the list (for every account):

| Row | Control | Values (default first) | Description copy |
| --- | --- | --- | --- |
| Sync window | Select | "14 days", "30 days", "90 days", "1 year", "All mail" | "How far back Hyperbox downloads mail for every account. Older mail loads when you scroll to the end of a list." |
| Block remote images | Switch | off | "Images from the web can tell senders when you read their mail. When this is on, each message offers “Show images”." |

- "Block remote images" on: the link "Allowed senders (%n)" shows under the row; it opens the list of senders and domains allowed with "Always from …", each with "Remove". Off (default): HTML and images show as sent (owner decision); no banner in the reader.
- A wider sync window starts a quiet sync (footer only, `old-mail.md`). A smaller one does not delete mail already here in the MVP.
- "Keep message bodies offline" and "Offline window" are gone (replaced by "Sync window").
- Artboard: **Accounts** (lever "remote": off; on with the allowed-senders link).

### S2. One account (artboard AccountPage)
- Trigger: a click on an account row. Page with "Back"; header: mark, name, "hossam@hyperbox.email · IMAP" or "hossam@gmail.com · Google".
- Rows:
  - **Name**: field "Account name"; "Shown next to the dot. Saved when you press Enter or leave the field." Enter on an empty field: "Enter a name.", focus stays; leaving it empty, or Esc, restores the saved name with no error.
  - **Color**: "The dot for this account. A color in use swaps with that account." Eight marks: four dots and four rings (blue, green, orange, violet). A mark in use names its account: tooltip "Green, used by Work. Picking it swaps the two." Keys: the marks are one tab stop (radio group); Left, Right, Home, End move focus; Space or Enter chooses (and swaps).
  - **IMAP account:** **Server** "mail.hyperbox.email · smtp.hyperbox.email" with "Edit" (a new connection test, `first-run-imap.md` F4); **Password** "Stored in your system keyring." with "Change password" (the dialog of `triage.md` H7).
  - **Google account:** no Server and no Password rows. **Google account**: "Signed in with Google. Google asks again every 7 days while Hyperbox is in testing." with "Sign in again" (opens Connecting). After the sign-in, focus returns to the button; toast "Gmail is signed in again." when the window is active.
  - **Remove account** (last, `danger`): "Deletes this account’s mail from this computer. Mail on the server stays." Opens S3.
- Artboard: **AccountPage** (lever "variant": imap; empty name; google).

### S3. Remove an account (artboard RemoveAccount)
- Dialog, danger: title "Remove Work?"; body "Hyperbox deletes Work’s mail from this computer and its sign-in details from the keyring. Mail on the server stays."
- Outbox has mail of this account: line "2 unsent messages in the Outbox will be deleted." and the button "Open Outbox" (closes the dialog with no change and opens the Outbox).
- Local drafts that did not reach the server: "One draft that is only on this computer will be deleted."
- Buttons: "Open Outbox" (when shown), "Cancel" (focus), "Remove account" (Ctrl Enter).
- After: the account leaves every list; toast "Work removed." (no undo).
- Last account removed: Welcome (`first-run-imap.md` F1).
- Artboard: **RemoveAccount** (lever "outbox": plain; 2 unsent; 1 local draft).

### S4. Many accounts (artboard AccountsSix)
- Unlimited accounts (decision). Accounts 1–4 get dots; 5–8 get rings in the same four colors; from the ninth the marks repeat. The name is always next to the mark or one hover away.
- "Add account" is never disabled.

## Notifications (HB-067; changed by HB-159, 2026-11-14)

Rows as in `notifications.md` "Settings":
- "Notify me about": "All new mail", "Mail from people" (default), "Nothing". It applies to every account.
- "Accounts": one Select per account, "Same as all accounts" (default) or one of the three choices. Hidden with one account.
- "Show the count on the Hyperbox icon" (on), "Start Hyperbox when I log in" (off), "Send a test notification".

The HB-067 switches go away. Migration: global off becomes "Nothing", global on becomes "Mail from people", an account switch off becomes that account's "Nothing".
Closing the window keeps Hyperbox running (owner decision), so there is no switch for it.
Artboard: **missing** (HB-159).

## Calendar (HB-160, 2026-11-14)

Nav: "Calendar" appears after "Notifications" when the calendar is built. Its "Notifications" section has the rows of `calendar.md` "Notifications" (Reminders, default reminder times, Invitations, Changes by others, "Notify about changes to", Changes on other devices, and "Mute reminders" per Calendar).
Artboard: **missing** (HB-160).

## Success measures

- Each change visible at once (under one frame for theme and density).
- 0 accounts removed without the dialog; 0 unsent messages or local drafts deleted without the dialog line that says so.

## Artboards

Published (HB-091): Settings, Accounts, AccountsSix, AccountPage, RemoveAccount.
Missing: the allowed-senders list, the Notifications page.

## Engine needs (CTO)

- `Store::update_account` (name, color) and an order field.
- Update an IMAP account's server settings after a new connection test.
- The sync window as a global setting read by every source (`sync_window`).
- The remote-content block switch and allow list (shared with `reading.md`).
- `remove_account` already returns the dropped Drafts; the app also deletes the keyring entry and the local Drafts.

## Open questions for the owner

None.
