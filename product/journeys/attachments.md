# Journey spec: attachments, thumbnails and the previewer

Task: HB-140 (PM part). Status: review; updated 2026-11-12 after the cross-review with the HB-140 boards (AttachmentChips, AttachmentPreview, AttachmentPreviewNarrow; `design/system/components/AttachmentPreview/README.md`) and with the owner's answers (`product/decisions.md`, "attachment previewer"). Next: Designer (artboards, the AttachmentPreview component), then the PM checks the boards against this spec.
Owner request (2026-11-12): preview files inside Hyperbox, as the best clients do, and leave the app only when the person asks. References: Apple Mail (thumbnails in the message, Quick Look on Space, drag out, Save All), Gmail web (thumbnail cards, a full previewer with arrows), Outlook and Spark (in-app preview), Geary (thumbnails, no previewer). This spec replaces the "Open starts the desktop app" rule of `reading.md` (attachment states A2–A4, A9).
UI copy in quotes; glossary words lowercase. Contractions: open owner question (`product/copy.md`); this spec uses full forms.

## Who and goal

A person who gets tickets, invoices, photos, contracts and screenshots by mail. **Goal:** see what a file is without leaving Hyperbox, in one click or one key; save, copy or drag it where it belongs; open it in another program only when they want to edit it.

## Rules

1. **Preview first** (owner decision). A click on the chip's preview icon (`eye`), or Space on a focused file, opens the previewer inside Hyperbox. Esc or the close button closes it; **Space does not close it**. "Open in app" is an explicit action.
2. **Safe preview.** The previewer never runs code and never uses the network. Images and PDFs render inside Hyperbox (Qt image readers, Qt PDF); scripts in PDFs and SVGs are off; external references are not loaded; HTML files show as text, never rendered.
3. **Files that can run a program stay download-only** (`reading.md` A8): no "Open in app", no "Open with". Text ones (scripts, `.desktop`) preview as text; binary ones show a card with "Save" only.
4. **Local thumbnails only.** Hyperbox makes thumbnails on this computer from the file itself, off the GUI thread. No thumbnail service, no network.
5. **Honest.** A type Hyperbox cannot preview gets a clear card with what it is and the actions that work. No blank pane, no spinner that never ends.
6. **Offline works for what is here.** A file on this computer previews, saves, copies and drags offline. A file that is not here says so.
7. **Nothing moves under the pointer.** A file is a 168 px tile with a 104 px thumbnail area; the thumbnail replaces the type icon in the same tile, at the same size. Previous and Next keep the modal's frame still.
8. **Numbers.** Sizes, counts and dimensions have a no-break space before the unit ("1.4 MB", "4 pages") and tabular figures where they line up or tick. A thousands separator only from five digits: "4032 × 3024", but "21,000 × 14,000".

## Names, keys and icons (one table, `actions.md`)

| Id | Name | Icon | Key (chip focused) | Key (previewer) |
| --- | --- | --- | --- | --- |
| `preview` | Preview | `eye` | Space; a click on the preview icon | — |
| `openInApp` | Open in app | `external` | Ctrl O | Ctrl O |
| `openWith` | Open with | `external` | — | — (in "…") |
| `save` | Save | `download` | Ctrl S | Ctrl S |
| `saveAll` | Save all | `download` | — | Ctrl Shift S |
| `copyFile` | Copy | `copy` | Ctrl C | Ctrl C |
| `showInFolder` | Show in folder | `folder` | — | — |
| `close` | Close | `x` | — | Esc |
| `nextFile` / `previousFile` | Next file / Previous file | `chevron-right` / `chevron-left` | Right / Left (between tiles) | Right / Left (tooltips "Previous file · 1 of 5  Left", "Next file · 3 of 5  Right", so nobody takes them for page arrows) |

- "Save" replaces "Download" on chips, menus and boards (the person chooses where the file goes; "Download" stays only in status text: "Downloading…"). "Open" becomes "Preview" (in Hyperbox) and "Open in app" (outside).
- "Open with" opens the desktop's own program chooser (the portal's "choose an app" dialog).
- "Save all" shows only when the Message has 2 or more files.

## Chips (the files on a Message)

### Parts and rules
- A tile (168 px): the 104 px thumbnail area (the thumbnail or the type icon), the name (cut in the middle), the size ("84 KB", no-break space). On hover or keyboard focus, a small raised group at the top right of the thumbnail: the preview icon (`eye`, tooltip "Preview  Space"), "Save" (`download`, tooltip "Save  Ctrl S") and "…" (the file menu).
- A click on the chip body focuses the chip (and shows its actions); it does not open anything. A click on the preview icon opens the previewer. Space (or Enter) on a focused tile opens the previewer. Left and Right move focus between the chips of a Message.
- Thumbnails: images (PNG, JPEG, GIF first frame, WebP, HEIC/AVIF when the desktop has the reader, BMP; SVG rendered with no scripts and no external refs) and the first page of a PDF, made on this computer, off the GUI thread, then cached. Other types: the type icon (document, sheet, slides, archive, audio, video, text, calendar, mail, app).
- A Message with 2 or more files: a "Save all (4)" link at the right of the files row.
- The file menu (right-click, the Menu key, "…"): "Preview", "Open in app", "Open with", separator, "Save", "Save all", "Copy", "Show in folder" (after a save). Download-only files: "Preview" (text only), "Save", "Copy".
- Drag a tile out to the file manager or another app: the file is copied there with its name. A file that is not here starts its download at top priority (C6) when the drag starts; a drop **before the download ends is refused** (the drop target shows "not allowed"; the tile keeps its progress), and the person drops again when it is here. (Wayland needs the data at the drop; the CTO checks the Qt drag API and may change this.) Offline and not here: the drag does not start; tooltip "Connect to the internet to download this file."
- Inline images (`cid:`) are part of the body, not chips (unless the sender also attached them as files).

### Background download (owner decision)
- Files of 5 MB or less, on Messages inside the sync window, download in the background so their chips get thumbnails and preview offline.
- **Lowest priority.** They use the lane below the mail sync and below body downloads (for Gmail, the lowest quota lane). One file at a time.
- **They stop when the person acts.** A background download pauses while the person opens, scrolls, searches, types or asks for any other fetch, and goes on after 5 s with no input. A file the person asks for (preview, save, open, drag) jumps to the top at once; a background download of that same file continues from where it is.
- Never on a metered connection (the desktop says so), never during a first sync, and never for files that can run a program.
- **Invisible on the chip.** A background download shows nothing: the chip keeps its type icon, and when the thumbnail is ready it crossfades in at the same size (`duration-base`). No progress line, no spinner, no percent.
- Larger files, and mail outside the window, download only when the person asks.

### Chip states
| # | State | Trigger | The chip shows |
| --- | --- | --- | --- |
| C1 | Rest, not here | the file is on the server only | type icon, name, size |
| C2 | Rest, here | the file is on this computer | the thumbnail (images, PDF) or the type icon; name, size |
| C3 | Background download | rules above | exactly C1 (nothing changes) until the thumbnail is ready, then C2 with a crossfade |
| C4 | Thumbnail being made | the file is here; the thumbnail is not cached yet | the type icon, then the thumbnail crossfades in |
| C5 | Hover or focus | the pointer, or Tab, Left/Right | `surface-card-hover`; the preview icon, "Save", "…"; the focus ring with the keyboard |
| C6 | Downloading for the person | Preview, Save, Open in app, Copy or a drag on a file that is not here | after `delay-spinner`: a 2 px `accent-solid` progress line at the bottom and, instead of the size, "40%" (tabular figures). A fast file goes straight to its result with no flash. In the previewer the overlay shows the progress (S2), and the chip shows it too |
| C7 | Saved | Save finished | a "Saved" badge at the bottom left of the thumbnail, with the link "Show in folder", for `duration-toast-life`; the name and size keep their place; then C2 |
| C8 | Failed | a download the person asked for failed | a 1 px `danger` ring; in the thumbnail area the type icon over "Download failed" in `danger`; the link "Try again" in place of the size. A failed **background** download shows nothing (C1) and tries again later |
| C9 | Offline, not here | no network | C1, with the preview icon, Save and Copy disabled; tooltip "Connect to the internet to download this file." |
| C10 | Offline, here | no network | C2; every action works |
| C11 | Too large | over 25 MB, not here | C1 with the size; Preview opens S7 |
| C12 | Can run a program | A8 types | the type icon (never a thumbnail); hover shows the preview icon only for text files, and "Save"; tooltip on the chip "Hyperbox does not open files that can run programs." |
| C13 | Thumbnail failed | the file is damaged or the reader fails | the type icon (no error on the chip); Preview shows S10 |
| C14 | Menu open | right-click, Menu key, "…" | C5 with "…" in its active state, the file menu |
| C15 | Dragging | a drag starts | the chip stays in place at 60% opacity; the drag image is the thumbnail or icon with the name |
| C16 | Narrow window | under 892 px (`width-medium`) | one tile per row at the full card width, with a 140 px thumbnail; the actions show on focus or a tap, in the same order |
| C17 | Composer | your own file | uploading (progress line and "Uploading · 40%"), "Upload failed" with "Try again", and "Remove attachment" (`x`) instead of "Save"; the preview icon works the same |

## The previewer

A large centered modal (owner, 2026-11-12, Quick Look style): 85% of the window, at most 1440 × 960 px, over the `scrim`; the mail stays faintly visible around it, so the person stays in the thread. Compact windows (under 892 px, `width-medium`): it fills the window. It follows the Dialog rules: a focus trap, the `scrim` token, the Esc order (an open menu first, then the previewer).

- **Header** (top): the type icon, the file name, the kind and size, the position "2 of 4" (with 2 or more files), then Save, "…" (Open in app, Open with, Copy, Save all, Show in folder), Previous and Next, and Close (`x`, tooltip "Close  Esc"). Before a file is open (S2, S4, S9) the meta is only the kind and size ("PDF · 1.4 MB"); the page count or the image dimensions come when the file opens ("PDF · 4 pages · 1.4 MB", "JPEG · 4032 × 3024 · 3.1 MB").
- **Content**: the preview, centered, fit to the space.
- **Previous and Next** are in the header (with 2 or more files); they wrap from the last file to the first. A screen reader hears the new position ("1 of 5").
- **Footer** (per type): zoom controls and the page indicator (PDF), the player (audio, video).
- Motion: the modal grows from the tile with a short scale and fade (`duration-base`); it shrinks back toward the tile of the file now shown when it closes. No scale in a compact window or with reduced motion (a fade only). A change of file crossfades the content only (`duration-fast`); the header text changes in place.
- Focus starts on the content. Tab moves through the header actions and the type controls. **Close:** Esc, the close button, or a click on the scrim (press and release both on the scrim, so a pan that ends outside does not close it). Focus returns to the tile of the file **now shown** (after Next, the next tile); if that tile is out of view, the reader scrolls it into view at once before the close. Space does **not** close the previewer (owner decision); Space acts on the focused control, else it does nothing.
- Key precedence: a focused control owns its keys. The seek bar takes Left and Right; a text field (the password, the page number) takes every printable key and Space.
- A screen reader hears "Preview, itinerary.pdf, 2 of 4".

### Per type

| # | Type | Preview | Controls |
| --- | --- | --- | --- |
| P1 | Image | the image, fit to the space; animated GIF and WebP play | zoom: Ctrl Plus, Ctrl Minus, Ctrl 0 (fit), Ctrl 1 (100%), Ctrl wheel or pinch; double-click toggles fit and 100%; pan by drag, touchpad, wheel, or Ctrl arrows when zoomed. Footer: "Fit", the zoom percent |
| P2 | PDF | pages in a vertical scroll, fit to width; text can be selected and copied; links show their address on hover and open in the desktop browser on click (as mail links), never in the preview | zoom as images; Page Up, Page Down, Home, End; footer "Page 2 of 12" (click to type a page) |
| P3 | Text and code | `.txt`, `.md`, `.csv`, `.log`, `.json`, `.xml`, `.yaml`, `.ics`, `.html` (as source), source files and scripts: prose files (`.txt`, `.md`) in Geist 14/22 at the 60ch measure, as plain-text mail; Geist Mono only for code and data (source, `.csv`, `.json`, `.xml`, `.yaml`, `.log`, `.ics`, `.html` as source); code wraps off with a horizontal scroll; the encoding is detected (UTF-8, else the declared charset) | Ctrl F find in the text (later slice); "Wrap lines" toggle for code |
| P4 | Audio | a calm card: the type icon, name, length; a player | play/pause button (Space or Enter on it), a seek bar (Left/Right on it ±5 s), the time "0:42 / 3:10", volume. No autoplay |
| P5 | Video | the first frame as a poster, then the video, fit to the space | as audio, plus full screen (F). No autoplay |
| P6 | Mail (`.eml`, `message/rfc822`) | the message as a read-only card: From, To, date, subject, its body (as the reader shows it), its own files as chips | its chips preview in the same overlay (a nested level, "Back" returns) |
| P7 | Other (Office, OpenDocument, archives, calendar files Hyperbox does not read, unknown) | a card: the large type icon, the name, the kind ("Word document", "ZIP archive"), the size; the line "Hyperbox cannot preview this kind of file." | "Open in app" (primary), "Open with", "Save" |

### States

| # | State | Trigger | What shows |
| --- | --- | --- | --- |
| S1 | Ready | the file is on this computer | the preview at once (under 150 ms for an image or the first PDF page) |
| S2 | Loading (not here yet) | the file is not here, online | owner decision: the overlay opens **at once** with a clean loading state. The header is complete (name, size, kind, "2 of 4", Save, Close). The content shows the thumbnail if one exists (else the large type icon) at its final place, and under it, after `delay-spinner`, one thin progress line and "Downloading · 1.2 MB of 4.0 MB" (no-break spaces, tabular figures). No spinner over the content, no skeleton pages. When the file arrives, the preview crossfades in (`duration-base`) and the line goes. Once shown, the progress line stays at least `min-spinner`. Offline mid-download: the line keeps its value and the text becomes the S3 line; back online it goes on. Left/Right still work (the download of the file you leave goes on at background priority; the new file shows its own state). Save during loading: the Save button keeps its pressed state with the tooltip "Saves when the download ends"; the file is saved when it arrives, then the "Saved" toast. Closing cancels only the downloads that nothing else asked for |
| S3 | Offline, not here | no network | the card: `wifi-off` "This file is not on this computer yet. Connect to the internet to preview it." Open in app, Save and Copy are disabled with the same reason. It downloads by itself when the network comes back while the overlay is open. Files that are here work as usual |
| S4 | Download failed | `Server`, a broken connection | `alert` (`danger`) "This file did not download." with "Try again" |
| S5 | Server busy | `Server` with `retry_after` | `clock` (`warning`) "Gmail asked Hyperbox to wait. The file downloads at 09:52." It goes on by itself |
| S6 | Gone on the server | `NotFound` | `trash` "This file is no longer on the server." Save and Open in app disabled |
| S7 | Too large to download for a preview | over 25 MB and not here | the card with the size: "This file is 180 MB. Download it to preview it." Buttons "Download and preview" (primary), "Save", "Open in app" (each downloads first) |
| S8 | Too large to show | an image over 100 megapixels, a text file over 1 MB | images: "This image is too large to preview. Open it in an app." with "Open in app"; text: the first 1 MB and a line at the end "Showing the first 1 MB. Open in app to see all." |
| S9 | PDF with a password | the PDF is encrypted | a small form in the content: `lock` "This PDF is protected with a password." Field "Password", button "Open". Wrong: field error "The password is not correct." The password is never stored; Save and Open in app work on the protected file |
| S10 | Cannot read | the file is damaged, or the type does not match its content | `alert` (`danger`) "Hyperbox cannot read this file. It may be damaged." with "Open in app" and "Save" |
| S11 | No player | the desktop has no codec for this audio or video | "Hyperbox cannot play this file on this computer." with "Open in app" and "Save" |
| S12 | Can run a program | A8 file types | text ones: the text (P3) with the line "Hyperbox does not open files that can run programs. You can save it."; binary ones: the card with that line and "Save" only. No Open in app, no Open with, in the header, the "…" menu or the chip menu |
| S13 | Compact window | the window is under 892 px (`width-medium`) | the previewer fills the window (no radius, no scrim margin); the header keeps the name, "2 of 4", Previous, Next and Close; the other actions move into "…" |
| S14 | One file | the Message has 1 file | no position, no arrows, no "Save all" |

### Actions and their results

| Action | Result | Toast |
| --- | --- | --- |
| Open in app | the desktop's default app opens a read-only temporary copy (portal "open file") | none |
| Open with | the desktop's app chooser, then that app | none |
| Save | the desktop file dialog (portal), the last folder used (first time: Downloads), the file's name | "Saved itinerary.pdf" with "Show in folder" |
| Save all | the desktop folder dialog; each file with its name; a name that exists gets " (1)" | "Saved 4 files" with "Show in folder". Offline with some files not here: the files here are saved; "Saved 2 files. 3 files are not on this computer yet." with "Show in folder" |
| Copy | the file on the clipboard (a file for file managers; image data too for images) | "Copied itinerary.pdf" |
| Drag out | the file copied to the drop place | none |
| A save that fails (no space, no permission) | — | error toast: "Could not save itinerary.pdf: the folder is read-only." / "…: the disk is full." |

- Temporary copies live in a private folder under the user's runtime directory (`0600`), and go when Hyperbox quits.
- "Open in app" for a file that is not here downloads it first (S2 in the chip), then opens it.

## Success measures

- A file on this computer previews in under 150 ms (image, the first PDF page) and every frame of zoom, pan and scroll stays within the display refresh.
- 0 network requests and 0 scripts from the previewer (a test with a PDF and an SVG that ask for remote content and run JavaScript).
- Thumbnails never slow the reader or the list: made off the GUI thread, cached, and the reader opens within its budget with 10 image files.
- Save or Copy a file in two actions or fewer; Save all in two.
- 0 previews of a file that can run a program by the desktop app (a test per A8 type).

## Artboards for the Designer

| Artboard | States |
| --- | --- |
| Chips (lever) | C1–C17: not here, here with thumbnails, background download (no change), thumbnail crossfade, hover and focus with the preview icon, Save and "…", downloading for the person, saved, failed, offline (here and not here), too large, can run a program, menu open, dragging, narrow, composer; "Save all (4)" |
| Previewer: image | P1 fit, zoomed with pan, 2 of 4 with arrows |
| Previewer: PDF | P2 pages and page indicator, S9 password (rest, wrong) |
| Previewer: text and code | P3 prose and code, S8 text cut |
| Previewer: audio, video | P4, P5, S11 |
| Previewer: mail file | P6 |
| Previewer: other types | P7 (Word, ZIP) |
| Previewer: loading and problems | S2 clean loading (with a thumbnail and with only a type icon), S3, S4, S5, S6, S7, S8 image, S10 |
| Previewer: download-only | S12 (script as text, binary card) |
| Previewer: narrow | S13 |
| Toasts | Saved, Saved 4 files, Copied, the save error |

Boards that change: ReadAttachments, ReadAttachmentsOffline, ReadAttachmentFailed, MenuAttachment, MenuAttachmentOffline ("Download" becomes "Save"; "Open" becomes "Preview" and "Open in app").

## Engine and build needs (CTO)

- The attachment bytes call with progress and cancel (HB-060), and a priority: "now" for the person's requests; "background" for files of 5 MB or less in the sync window, in the lowest lane (below sync and body downloads), one at a time, paused while the person acts and for 5 s after the last input, off on metered connections and during a first sync.
- A local thumbnail cache (by account, message and part; removed with the account and with the message).
- Content sniffing: the type from the bytes, not only the declared MIME type (for A8 and for S10).
- Qt PDF (password, text selection, links), Qt Multimedia, Qt image readers with size limits; SVG with scripts and external refs off.
- Portals: open file, app chooser, file and folder dialogs; the clipboard with file URIs; drag out with delayed data for files that are not here.
- A private temporary folder, cleaned at quit.

## Open questions for the owner

None. Decided (`product/decisions.md`, 2026-11-12): background download of files of 5 MB or less in the sync window at the lowest priority, invisible on the chip; opening by the preview icon or Space; closing by Esc or the close button, never Space; Save and next/previous in the previewer; the previewer opens at once with a clean loading state; every state mapped; the boards pass the council.
