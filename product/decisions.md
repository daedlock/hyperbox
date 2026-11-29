# Owner decisions

The owner's product decisions, newest first. Specs and tasks follow these; a change needs the owner.

## 2026-11-12

| Topic | Decision |
| --- | --- |
| Connect Gmail | Continue with Google adds an IMAP and SMTP account using Google sign-in. The selected IMAP folder uses IDLE. Existing Gmail API accounts keep working with their original local data until removed and added again. |

## 2026-11-11 (owner, PM use-case audit: `product/use-cases.md`)
| Topic | Decision |
| --- | --- |
| Use one account on its own | An important flow. The icon rail becomes a sidebar that expands, and collapses back to today's rail. The sidebar holds the accounts, their folders and the menu. |
| Scope inside one account | Starred, Sent, Drafts and Archive follow the account you are in. The header names the account; compose sends from it. |
| Leave an account out of the Unified Inbox | Not in the MVP. |
| Tracking pixels | Not blocked. With images on, Hyperbox loads all remote content as sent (the Settings switch still blocks all of it). |

## 2026-11-11 (MVP questions)
| Topic | Decision |
| --- | --- |
| Gmail | The Gmail API with test users (Google app in Testing mode: listed test users, sign-in again every 7 days). Verification later. IMAP with app passwords stays available. |
| Compose format | Plain text only in the MVP. |
| Default From | A reply sends from the thread's account. A new message sends from the last used account. |
| Self-signed certificates | Not accepted; refuse and explain. |
| Server search | Local results as you type; the servers are searched after a 1 s pause, and their extra results show below. |
| "Always show images" | The sender's domain; the exact address for public domains (gmail.com and similar). |
| Undo (Z) | The last action only, while its toast shows. |
| Number of accounts | Unlimited. The design needs an account color rule beyond the 4 colors. |
| Subject missing | Send without a warning. |
| Signatures | Not in the MVP. |
| Selection count | "3 selected". |
| Extra actions (spam, add to folder, delete one message) | Not in the MVP (owner: no preference; the recommended default). |
| "Continue with Google" | Shown to everyone. If Google blocks a person who is not a test user, our timeout copy explains and offers IMAP with an app password. |
| Google "G" on the button | The full-color G, as Google's sign-in rules ask. It is the only color logo in the app. |

## 2026-11-11 (CTO defaults; the owner can change any of them)
| Topic | Decision |
| --- | --- |
| HTML mail before HB-046 | Show HTML mail as sent (artboard ReadHtml). Themed HTML comes with HB-046. |
| Scheduled send | Needs Hyperbox open in the MVP. A send time that passed while Hyperbox was closed sends at the next start. |
| No keyring | Stop and explain (no own encrypted file in the MVP). |
| "Sign-in needed" while in the background | One desktop notification per account (HB-067). |
| Select all | `Ctrl A` selects every thread in the list (HB-063). |
| Recent searches, "Best match" order | After the MVP, with search part 2 (HB-054, HB-055). |
| Notifications in Settings | Hidden until HB-067 is built. |
| More than 4 accounts | Decided by the designer in M1: accounts 5-8 get rings in the same four colors, then the marks repeat. |

## 2026-11-11 (owner, after the first real Gmail sync)
| Topic | Decision |
| --- | --- |
| HTML and remote images | On by default (owner: "we should not be blocking html … lets make images and html enabled by default"). Settings (HB-065) gets a switch to block remote images. Scripts stay off; links still open in the desktop browser. |
| How much mail to sync | Not the whole mailbox. Like the Gmail app (30 days) and Geary (2 weeks by default): headers for the last 30 days, bodies when opened and in the background for that window. Older mail loads on demand: scrolling past the end fetches the next older page from the server, and search asks the server. A setting can widen the window (HB-065). |
| Sync progress in the mail list (revised 2026-11-12) | The footer shows a spinner and “Syncing…” throughout a sync. Hover or keyboard focus reveals the active accounts, what is happening, and any reported progress. The search and mail rows stay beside each other. |

## 2026-11-11 (owner: "lets do like geary")
| Topic | Decision |
| --- | --- |
| Approach | Follow Geary's approach on all 10 points in docs/research/geary.md. |
| Sync window | 14 days by default (Geary's default), replacing the 30 days above. Older mail loads when the list is near its end (50 more, local first, then the server). A setting can widen it (HB-065). |

## 2026-11-11 (owner, PM questions 10, 13, 14)
| Topic | Decision |
| --- | --- |
| Closing the window | Hyperbox keeps running in the background (desktop background permission; tray icon where the desktop has one) and notifies about new mail. |
| Label chips in list rows | No chips. Labels show in the reader header and the sidebar. |
| Gmail "Important" and inbox categories | Show the categories (Promotions, Social, Updates, Forums) as folders in the sidebar; one Inbox list, no tabs. "Important" stays hidden (owner, 2026-11-12). |

## 2026-11-12 (owner, responsiveness)
| Topic | Decision |
| --- | --- |
| Width classes | Expanded from 1212 px (sidebar + list + reader); medium from 892 px (list + reader, sidebar as overlay); compact below 892 px: one pane at a time (sidebar OR list OR thread), a push/pop stack like Geary. |

## 2026-11-12 (owner, notifications)
| Topic | Decision |
| --- | --- |
| Desktop notifications | Linux: the freedesktop.org Desktop Notifications spec (org.freedesktop.Notifications on the session bus) so it works on every distro and desktop (GNOME, KDE, XFCE, mako, dunst, swaync); the xdg-desktop-portal Notification API only inside a sandbox (Flatpak). A Rust `Notifier` trait keeps the app logic OS-independent; macOS and Windows implementations come later. |

## 2026-11-12 (owner, attachment previewer)
| Topic | Decision |
| --- | --- |
| Background download of small files | Yes: files of 5 MB or less inside the sync window download in the background, at the lowest priority, so they never slow the app or the mail sync (they use the quota lane below sync and stop when the person acts). The loading state of a chip must be clean. |
| Opening and closing the previewer | Opening: a click on the chip's preview icon, or Space on a focused attachment. Closing: Esc or the close button; Space does not close it. In the previewer: download (Save) and next/previous attachment. |
| Preview of a file not downloaded yet | The previewer opens at once with a clean loading state and shows the file when it arrives. |
| Quality bar | Every state is mapped (chips and previewer), and the designs pass the design council (all five above 9.5). |
| Files dropped with no composer open (HB-151) | A new message with the files, from the default account. Never a guessed reply. To reply with files: R, then drop. |
| "Attach files" key (HB-151) | Ctrl+Shift+A. |
| File sizes in compose (HB-151) | The size when sent (what the provider limit counts), not the size on disk. |
| Long threads (HB-147) | Threads of 6+ messages fold runs of 3+ read messages; the first, the newest two, unread, search matches and drafts always show; "Show 10 more" and "Show all". |
| File size in compose (HB-151) | Every composer (sheet, inline reply, forwarded files) shows small file chips. The large attachment tile is only for files in a message in the reader. |
