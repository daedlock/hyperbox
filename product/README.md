# Hyperbox: the product

Status: phase 1 (observe only), 2026-11-11. Owner of this folder: the product manager (PM).
Words follow `CONTEXT.md`. In UI copy, glossary words are lowercase; in these docs they have capitals.

## What Hyperbox is

Hyperbox is a desktop email client for Linux. It shows the mail of many Accounts in one calm window. It keeps all mail on this computer. It has no servers of its own.

## Who it is for

- **The person with several Accounts.** For example: a personal Gmail, a Fastmail address, and a work IMAP Account. Today this person opens three web tabs or one heavy client. They want one Unified Inbox and one place to search.
- **The Linux desktop user who cares about the tools.** They use KDE, GNOME or a tiling window manager. They want an app that follows the desktop theme and accent, starts fast, and runs at the display refresh rate.
- **The privacy-minded user.** They do not want a third-party server between them and their mail. They want a clear switch to block remote images, and no scripts in mail.
- **The keyboard-capable user.** They can do all work with the keyboard. They do not want a "hacker" look to get it.

Hyperbox is not for: teams that need shared inboxes or CRM features. The calendar comes after the mail MVP (owner, 2026-11-13; spec `journeys/calendar.md`).

## Jobs people hire Hyperbox for

| # | Job | Journey (`journeys.md`) |
| --- | --- | --- |
| 1 | "Connect my Accounts in a few minutes, and trust Hyperbox with them." | J1, J2 |
| 2 | "Show me what needs me, from every Account, and let me clear it fast." | J3 |
| 3 | "Let me read a Thread and answer it without losing context." | J4 |
| 4 | "Find that Message from last year." | J5 |
| 5 | "When I send, it leaves. When I make a mistake, I can take it back." | J6 |
| 6 | "Let me work on the train. Do not lose what I did." | J7 |
| 7 | "Tell me clearly when an Account needs me, and how to fix it." | J8 |
| 8 | "Keep many Accounts apart at a glance, but in one place." | J9 |

## Principles

1. **Calm.** Grey surfaces. Color has a meaning only: one accent for attention, one dot color per Account, and status colors for real events. Mail from people is bright. Automated Messages are dim. No badges that shout. Errors say what happened and what to do.
2. **Local-first.** The UI reads only the local store. An action changes the store first and the server later. Hyperbox works offline. It never loses a user action or a Message without a clear message to the user.
3. **Keyboard-capable, not keyboard-looking.** Every action has a key. Keys show only in tooltips, menus, the command palette and the `?` sheet.
4. **One accent.** Electric indigo, or the desktop accent in the System theme. Primary buttons are mono, never accent.
5. **Every state is designed.** Hover, pressed, focus, selected, disabled, loading, empty, error, offline and slow. A state without an artboard is a gap, not a detail.
6. **Safe by default.** No JavaScript in mail; links open in the desktop browser. HTML and remote images show as sent (owner decision, 2026-11-11); one switch, "Block remote images", blocks all remote content, with a per-sender allow list. Credentials only in the system keyring.

## How the PM works with the team

The process is in `CLAUDE.md` ("How the team works"). The PM part:

1. **Product (PM, phase 2).** The PM writes a journey spec in `product/` before design starts. A spec has: who, goal, steps, every state (empty, error, offline, slow), and a success measure. The owner approves it.
2. **Design (Designer).** The Designer makes an artboard for each step and state in the spec. The owner approves the renders (the council runs only when the owner asks). The artboard is published. The PM checks that each spec state has an artboard.
3. **Plan.** The spec and artboards become project items, contracts and ADRs. The PM checks that each spec step maps to a task "Done when" line. The PM proposes engine gaps to the owner; contract changes need the owner's approval.
4. **Build and review.** Builders and the reviewer work as `CLAUDE.md` says. The PM does not change code or contracts.
5. **Accept (PM).** After the merge and the Designer's check of the look, the PM walks the journey in the running app, step by step, state by state. The PM writes the result (pass, or a gap with evidence) in the private project item.

Ask the owner questions directly in the chat thread.

## Files

| File | Content |
| --- | --- |
| `journeys.md` | The core journeys, step by step, with artboard and engine coverage. |
| `gaps.md` | Ranked gaps that would hurt a real user most, with a proposed owner. |
| `copy.md` | Copy style for the app (no contractions; who speaks; toasts) and the strings to change. |
| `phase-2.md` | What the PM does first when active, and the first journey specs. |

The [calendar command palette spec](journeys/calendar-command-palette.md) defines Ctrl+K commands, availability, scope, focus and acceptance checks for Mail and Calendar.
