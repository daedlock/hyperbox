# User guide

How to use the parts of Hyperbox that need more than one line. For a first look, run the demo: `cargo run -- --demo`.

## Google Calendar

Open **Calendar** in the app rail and select your Gmail or Google Workspace account. Click **Connect** next to its address and approve read-only calendar access in your browser. This also works when the account uses a Gmail IMAP app password. Each account has its own calendar permission.

Choose **Day**, **Week** or **Month** to see your primary and shared calendars. Click an event to see guests and join a meeting. Click or drag an empty time slot in Day or Week to create an event. Add guests by email and select **Add Google Meet** if needed. Open an event you organize and choose **Edit** to change its details or guest list.

The first save asks for Google permission to write events. Saving guest changes sends invitation updates through Google. Open a new date range or choose **Refresh calendars** to fetch changes. You can read previously fetched dates offline. Saving changes currently requires a connection.

Choose **Does not repeat** in the new-event card to set a repeat schedule. For a custom schedule, choose the interval and when it ends. To act on an existing event, open its card, right-click it, or focus it and press <kbd>Shift</kbd>+<kbd>F10</kbd>. Invited guests can answer Yes, Maybe or No. Organizers can delete one occurrence, this and following occurrences, or the whole series. Removing an invitation from your own calendar is a separate action. For a future-only response on an open-ended invitation that has already started, use **Open in Google Calendar**. Hyperbox can apply the response directly to a finite invitation with up to 730 outstanding changes.

For a development build, enable the **Google Calendar API** in the Google Cloud project that owns your desktop OAuth client (see [Sign-in clients](../README.md#sign-in-clients-for-source-builds)). The app uses the same desktop client as Gmail sign-in. If the OAuth app is in Testing, use an account listed under its test users. [Google Calendar API setup](https://developers.google.com/workspace/calendar/api/quickstart/python#enable_the_api)

## Sender photos

The thread list and message headers share one avatar cache in the mail profile at `cache/avatars/avatars.sqlite3`. Hyperbox checks the sender's address against local Evolution address books. Building with the `libebook-1.2` development files enables that source on Linux. Initials show while a lookup runs or when no photo is available.

In **Settings → Accounts**, turn on **Company logos** to look up company domains, or **Gravatar photos** to look up a hash of the sender's address. Both switches start off. Builds read `HYPERBOX_LOGO_DEV_TOKEN` from the project-root `.env` file (or the build environment in CI). Only the Logo.dev publishable key (`pk_…`) goes into the executable. Users can turn on company logos without a key of their own. [Logos provided by Logo.dev](https://www.logo.dev).

## Desktop notifications

Hyperbox sends new-mail alerts to the desktop notification service: the freedesktop notification service on Linux, Notification Center on macOS. The system controls their look, sound and Do Not Disturb. Use **Settings → Notifications** to choose which accounts can send alerts. On Linux, notifications need the desktop entry; on macOS, allow them at the first start. See [Install](install.md).

## Theme

**Settings → Appearance → Theme → System** follows your desktop: light or dark, and its accent color. On macOS, Hyperbox reads the system appearance and accent color. On Linux, it reads the XDG portal, KDE's `kdeglobals` and a [matugen](https://github.com/InioX/matugen) palette file; the template is in `crates/desktop/matugen/`. See [ADR 0005](adr/0005-system-theme-from-the-desktop.md).
