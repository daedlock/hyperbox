# Calendar commands in Ctrl+K

A person reading mail can find their next meeting or start an event without losing their place. A person already in Calendar can navigate or act on the selected occurrence by keyboard. Use the existing command palette, search field, arrow keys, Enter and Escape. This is the product specification for the palette.

| Command | Where it appears | Result |
| --- | --- | --- |
| Add event | Mail and Calendar | Open the compact New card on the focused date in Calendar, or today from Mail. Prefill an empty selected time range when available. Offer calendar setup if there is no writable destination. Search aliases include “new”, “create”, “schedule” and “repeat”. |
| Today’s events | Mail and Calendar | Show the local day’s agenda in the palette. Put all-day events first and timed events in start order. Include ongoing events that began yesterday. Show time and account/calendar names to distinguish duplicate titles. Enter opens the exact occurrence in Day view. |
| Open Calendar | Mail | Open the last calendar view and scope. On first visit open the current week. |
| Go to today | Calendar | Keep Day, Week or Month and the current calendar scope. Navigate to today in the user’s display time zone. |
| Go to date… | Calendar | Open the date picker on the focused day. Enter opens that date and Escape returns to the palette. |
| Day view / Week view / Month view | Calendar | Change the view around the focused date. Indicate the active view. |
| Search events… | Mail and Calendar | Search locally cached events within the displayed scope. Label the date coverage. Show title, date, time and calendar in each result. Enter opens one occurrence. |
| Refresh calendars | Calendar, with a connected account | Refresh the visible range in the selected scope. Reuse the page’s sync status and in-flight request. |
| Open event / Join meeting / Edit event | Calendar, with one selected occurrence | Open its details, launch its verified meeting link or open the compact editor. Show Join for an active meeting. Show Edit for an organizer with write access. |
| Accept / Maybe / Decline | Calendar, with a selected invitation the account can answer | Show the current response. Open the same response and recurrence scope flow as the event card. Search aliases include “RSVP”, “yes” and “no”. |
| Remove from my calendar… | Calendar, with an invitation on the user’s own calendar | Confirm removal of the local calendar copy through the same action as the context menu. |
| Delete event… | Calendar, with a selected event the account can delete | Open the same confirmation and scope picker as the context menu. Enter on the palette row alone never deletes an event. |

Global commands appear from Mail without requiring a selected message. Selected-event commands appear under the event title. Use one capability check and action handler for the palette, context menu and event card. Resolve the selected event again when executing a command so a sync, account change or deleted occurrence cannot redirect an action.

Today’s events uses the calendar scope and visibility settings, with unified visible calendars as the default. Mark cancelled and declined events consistently with the grid. Show an offline indicator with cached results. Distinguish “No events today”, “This day has not synced” and “Connect a calendar”. Opening or filtering the palette reads the cache on demand. Never start a remote query per keystroke or construct the calendar at mail startup.

## Acceptance

- From Mail, type “today”, open the second of two identically named meetings on different accounts, then return to the original mail selection.
- At midnight and across a daylight-saving change, the agenda uses the local day and includes overlapping all-day and overnight events once per occurrence.
- From a busy Month day, trigger a response from Ctrl+K. The guest identity, event and scope match the card and right-click menu. A viewer sees only permitted actions.
- Escape backs out of a nested result or scope picker without changing the event. Closing the palette returns focus to its launcher. A stale target reports that it changed.
- With an active draft, preserve text, focus, unsaved inputs and pending writes. Screen readers announce the command group, selected occurrence and current response.
