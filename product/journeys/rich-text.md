# Journey spec: rich text in the composer

Task: HB-158 (PM part). Status: draft for the owner, 2026-11-14. Next: the owner approves, then the Designer makes the artboards, then the CTO writes the editor ADR.
Owner request (2026-11-14): "Rich text editor supporting markdown, html..etc in composing."
This spec extends `compose.md` (ComposeSheet and InlineReply) and replaces its rule 6 ("Plain text in the MVP") and the decision "Compose format: plain text only" in `product/decisions.md` when the owner approves it. Drafts follow HB-062; files follow C6 (HB-151). Words follow `CONTEXT.md`; UI copy in quotes, glossary words lowercase.

## Who and goal

- **The person who writes real mail.** They send steps, a list of dates, a link to a document, a quote from the last mail. Today these become one grey block of text. They want a list to look like a list, and a link to be a word, not a long URL.
- **The person who knows Markdown** (developers, Linux users). They type `**bold**`, `- ` and `` ` `` without thinking. They want the composer to understand it, and never to fight them.
- **The person who pastes.** They copy a paragraph from a web page, a document or another mail. They want the words and the simple formatting, not the other site's fonts, colors and tracking.
- **The person who must send plain text** (mailing lists, kernel and project lists, some companies). They want plain text with one switch, and a promise that nothing else is sent.

**Goal:** write a clear, lightly formatted Message with the keyboard alone, paste from anywhere without dirt, and know that every recipient can read it, also in a plain-text client.

**Not the goal:** a word processor. Hyperbox has no fonts, colors, sizes, alignment or tables in the composer.

## Rules

1. **Calm and small.** A short formatting set (below). Everything else is removed on paste and never sent.
2. **Markdown is a way to type, not a file format.** Shortcuts turn into formatting as you type. The person sees formatted text, not marks. One Ctrl Z right after a change gives back the typed marks.
3. **Paste is clean.** Pasted HTML keeps only the formatting set. Nothing from a paste runs, loads from the network, or tracks the reader.
4. **Every mail has a good plain part.** A rich Message goes out as `multipart/alternative`: an HTML part and a `text/plain` part that reads well alone.
5. **Plain text is one switch away.** Per Message, and as a setting for new Messages. In plain-text mode Hyperbox sends `text/plain` only.
6. **Drafts are never lost** (HB-062, `compose.md` rules 1–4). The formatting is part of the Draft. A crash loses at most 1 s of typing, and never the formatting of what was saved.
7. **Local-first, no network while you write.** No link previews, no remote images, no link checks, no spell-check service.
8. **Keyboard-capable, not keyboard-looking.** Every format has a key or a Markdown shortcut. Keys show only in tooltips, menus, the palette and the `?` sheet.

## The formatting set

| Format | In? | Why |
| --- | --- | --- |
| Bold | Yes | The most used emphasis in mail. |
| Italic | Yes | Titles, light emphasis. |
| Underline | **No** | In mail, underlined text looks like a link. No Markdown syntax. Pasted underline keeps its text and loses the line. (Question RT1.) |
| Strikethrough | Yes | Corrections in a thread ("the meeting is ~~Monday~~ Tuesday"). Markdown has it (`~~`). |
| Links | Yes | A word in place of a long URL. |
| Bulleted list | Yes | The main reason people want rich mail. Up to 3 levels. |
| Numbered list | Yes | Steps. Up to 3 levels; numbers count by themselves. |
| Quote (block) | Yes | Quote a part of the last mail in the answer. |
| Inline code | Yes | Commands, file names, ids. Monospace. |
| Code block | Yes | Logs and snippets. Monospace, lines kept, no wrap inside a word. No syntax colors. |
| Headings | **Yes, 2 levels** | Long mails (a weekly update, a trip plan) need sections. Two levels are enough; more makes a document, not a mail. "### " and deeper become level 2. (Question RT2.) |
| Inline images | Yes (rich mode) | See "Inline images". |
| Line break, paragraph | Yes | Enter makes a new paragraph; Shift Enter a line break in the same paragraph. |
| Horizontal rule, tables, task lists, colors, highlight, fonts, sizes, alignment, sub/superscript, emoji picker | No | Out of scope (below). |

Rules for the set:
- Formats combine where it makes sense: bold italic, a bold link, a link in a list, a list in a quote.
- Inside inline code and code blocks there is no other formatting: no bold, no links, no Markdown shortcuts. The toolbar buttons for them are disabled there, with the tooltip "Not available in code".
- A heading is one paragraph. It cannot be in a list or a quote.

## Steps

1. Open the composer (`compose.md`: C, R, Shift R, F, `mailto:`). It opens in rich mode, or in plain-text mode by the setting (see "Plain-text mode").
2. Type. Markdown shortcuts format as you type. Or select text and press a key, or use the toolbar.
3. Paste from anywhere. HTML pastes clean; Markdown text pastes formatted; Ctrl Shift V pastes plain text.
4. Add links (paste a URL on selected text, or Ctrl K with a selection).
5. Send (Ctrl Enter). The recipient gets HTML and a plain part.

## Markdown shortcuts

### As you type

The change happens when the person types the last character of the pattern (the space after a block mark, the closing mark of an inline format).

| Type | Result |
| --- | --- |
| `**text**` or `__text__` | **bold** |
| `*text*` or `_text_` | *italic* |
| `~~text~~` | strikethrough |
| `` `text` `` | inline code |
| `- `, `* ` or `+ ` at the start of a paragraph | bulleted list |
| `1. ` or `1) ` (any number) at the start | numbered list, starts at that number |
| `> ` at the start | quote |
| `# ` / `## ` (and `### ` …) at the start | heading level 1 / level 2 |
| ```` ``` ```` then Enter at the start | code block |
| A URL (`https://…`, `www.…`) or an address (`name@example.com`) followed by a space or Enter | a link (`https://`, or `mailto:`) |

Rules:
- **No surprises inside words.** `snake_case_name`, `2*3*4` and `file_name.txt` stay as typed: an inline mark works only at a word edge, and the text inside it cannot start or end with a space.
- **Undo an auto-format.** Ctrl Z right after a change gives back the exact typed characters, with the caret where it was. It counts as one undo step. A second Ctrl Z undoes the typing as usual.
- After an undo, the same text does not format again until the person types a new character that completes a pattern.
- Backspace right after a block change (list, quote, heading, code block) also gives back the mark ("- ", "> ", "# "), as in Linear, Notion and Slack.
- Not in code. Not in recipient fields or the subject.
- In plain-text mode no shortcut formats anything. The text is sent as typed.
- The `?` sheet has a "Markdown in the composer" group with every row of this table.

### Lists, quotes and code: keys inside a block

- Enter in a list item makes the next item. Enter in an empty item ends the list (a normal paragraph). The same for a quote: Enter on an empty line ends it.
- Tab in a list item indents it one level (up to 3); Shift Tab outdents it. Outside a list, Tab leaves the text as today (to the file tray, then the footer); it never inserts a tab character. In a code block Tab also leaves the text, so the keyboard is never trapped; 4 spaces come from typing them.
- Backspace at the start of a list item, a quote line or a heading removes that format and keeps the text.
- Enter in a code block makes a new line in the block. Two Enters on empty last lines end the block (the empty lines go). Arrow Down on the last line also leaves it. Ctrl Enter stays Send.

### Markdown on paste

- A paste whose only content is plain text, and that has clear Markdown structure (at least one block mark at a line start, such as "- ", "1. ", "> ", "# ", a ```` ``` ```` fence, or a `[text](url)` link), pastes as formatted text.
- `[text](https://…)` becomes a link. Markdown images `![alt](url)` become their alt text with a link: remote images are never loaded (rule 7).
- One Ctrl Z right after gives back the paste as plain text (not the state before the paste). A second Ctrl Z removes the paste.
- Plain text with no Markdown structure pastes as text, with its line breaks. URLs in it become links.
- Ctrl Shift V always pastes plain text, as typed, with no Markdown.

## Pasted HTML

Pasted HTML goes through one sanitizer (the same one that cleans quotes, imported Drafts and signatures). It runs off the GUI thread.

**Kept** (mapped to the formatting set):
- Paragraphs and line breaks.
- Bold (`b`, `strong`, and a `font-weight` of 600 or more), italic (`i`, `em`, `font-style: italic`), strikethrough (`s`, `del`, `strike`, `text-decoration: line-through`).
- Links with `https:`, `http:` or `mailto:` addresses. The link text stays.
- Lists (`ul`, `ol`, `li`), up to 3 levels; deeper levels join level 3.
- Quotes (`blockquote`).
- Code (`code`, `kbd`, `samp`, `pre`, and text in a monospace font family).
- Headings: `h1` becomes level 1; `h2` to `h6` become level 2.
- Images that are in the clipboard as data (a copied image, `data:` images in the HTML): they become inline images (rich mode) or files (plain mode).

The sanitizer reads styles to find bold, italic, strike and code **before** it removes them. Google Docs and Word paste bold as a styled `span`, and Google Docs wraps all text in a `b` with normal weight: the result must match what the person saw.

**Removed:**
- Scripts, `noscript`, `iframe`, `object`, `embed`, `applet`, `svg`, `math`, `canvas`, `audio`, `video`, `form`, `input`, `button`, `select`, `textarea`, `meta`, `link`, `base`, `style` blocks, HTML comments and Office conditional comments.
- All attributes except a link's address and an image's alt text: no `class`, `id`, `style`, `on…` event handlers, `data-…`, `target`.
- Fonts, font sizes, colors, backgrounds, alignment, margins, line height, letter spacing, text direction marks from styles (the text direction of the words stays; question 11 in `tasks/QUESTIONS.md` covers RTL).
- **Remote images and tracking pixels:** every image with an `http:` or `https:` address is removed and never loaded, also when "Block remote images" is off. A large image with alt text leaves its alt text; a 1×1 image or one with no alt text leaves nothing.
- **Hidden text:** text that the source hid (`display: none`, `visibility: hidden`, a font size of 0, `mso-hide`, the `hidden` attribute) is removed, not shown. Without this rule, removing the styles would show hidden text.
- Links with other schemes (`javascript:`, `data:`, `file:`, `vbscript:`, app schemes): the link goes, the text stays.
- Underline: the line goes, the text stays (unless the owner keeps underline, RT1).
- Tables: each row becomes one paragraph; its cells are separated by a tab character in the text. Nested tables flatten the same way.
- Horizontal rules: a blank paragraph.

**Paste as plain text:** Ctrl Shift V, and "Paste as plain text" in the text context menu. It pastes the clipboard's plain text; if there is none, the text of the HTML with its line breaks, and nothing else.

**Into plain-text mode:** a normal paste (Ctrl V) of HTML pastes its plain form (the same rule as the sent plain part, below), so lists keep "- " and links keep their address.

## The toolbar

- **Where:** one row directly above the footer, below the file tray, in the ComposeSheet and in the InlineReply. It never scrolls with the text.
- **Shown or hidden:** hidden by default. The footer has a "Formatting" button (`type` icon, Ctrl Shift F) that shows and hides the row. Hyperbox remembers the choice for all composers. Hidden or shown, every key and shortcut works. (Question RT3.)
- **Buttons, in groups:** "Text style" menu (Normal text, Heading 1, Heading 2) · "Bold", "Italic", "Strikethrough" · "Link" · "Bulleted list", "Numbered list" · "Quote", "Code", "Code block" · "Plain text" (the mode switch, at the end, after a separator).
- Compact windows (under 892 px) and narrow inline replies: the row keeps "Bold", "Italic", "Link", "Bulleted list", and puts the rest in a "More formatting" menu at its end. No wrap to two rows.
- **States:** a button is "on" when the caret or the whole selection has that format; "mixed" (shown as off) when only part of the selection has it, and a press then applies it to all. Disabled in code (see the set rules), with the reason in the tooltip.
- Each button has a tooltip with its name and key ("Bold · Ctrl B").

### Keys

Keys work in the text of the ComposeSheet and the InlineReply. They show only in tooltips, menus, the palette and the `?` sheet.

| Action | Key | Note |
| --- | --- | --- |
| Bold | Ctrl B | |
| Italic | Ctrl I | |
| Strikethrough | Ctrl Shift X | as Slack and Linear |
| Inline code | Ctrl E | as Notion and Linear |
| Link | Ctrl K **with a text selection** | Without a selection, Ctrl K opens the command palette as everywhere (`actions.md`), and the palette has "Insert link". Linear does the same. (Question RT4.) |
| Bulleted list | Ctrl Shift 8 | as Gmail and Google Docs |
| Numbered list | Ctrl Shift 7 | as Gmail and Google Docs |
| Quote | Ctrl Shift 9 | as Gmail |
| Code block | Ctrl Alt C | |
| Heading 1 / 2 / normal text | Ctrl Alt 1 / Ctrl Alt 2 / Ctrl Alt 0 | as Google Docs |
| Remove formatting (selection) | Ctrl \ | as Google Docs and Gmail |
| Paste as plain text | Ctrl Shift V | |
| Show or hide the toolbar | Ctrl Shift F | |
| Indent / outdent a list item | Tab / Shift Tab | only in a list |

- Ctrl U in the text does nothing while underline is out (it is "View original" only in the reader).
- The palette has every action above while the composer has focus ("Bold", "Bulleted list", "Plain text mode", …).

## Links

- **Insert:** select text, then Ctrl K or "Link". A Popover opens under the selection with one field, "Address", and "Apply". With no selection ("Insert link" from the palette or the toolbar), the Popover has two fields: "Text" and "Address".
- **Address rules:** `example.com/x` becomes `https://example.com/x`; `name@example.com` becomes `mailto:name@example.com`. A space, or a scheme other than `https:`, `http:` or `mailto:`, shows the field error "Enter a web or mail address." and "Apply" is disabled.
- Enter applies; Esc closes the Popover and changes nothing; focus goes back to the text with the same selection.
- **A link in the text:** it shows in the accent color with an underline (the design system link style). When the caret is in a link, or the pointer rests on it for `delay-tooltip`, a small Popover shows the address (cut in the middle) and three buttons: "Open link" (opens in the desktop browser), "Edit link" (the insert Popover, filled), "Remove link" (the text stays). Ctrl click opens the link.
- **Paste a URL on selected text:** the selected text becomes a link to that URL, and the text stays. Ctrl Z right after gives the URL as pasted text in place of the selection. Ctrl Shift V pastes the URL as text and replaces the selection, as normal.
- **Paste a URL with no selection:** the URL pastes as a link whose text is the URL.
- **Typed URLs** become links after a space or Enter (Markdown table above); Ctrl Z right after undoes it.
- A link never gets tracking parameters, redirects or a preview card. Hyperbox sends the address exactly as the person entered it.

## Plain-text mode

- **Per Message:** "Plain text" in the toolbar (also in the palette: "Plain text mode", and in the composer's More menu when the toolbar is hidden). It is a toggle; its state shows in the toolbar and as a small "Plain text" label in the footer while it is on, so the mode is clear with the toolbar hidden.
- **Setting:** Settings › Compose › "Write new messages in": "Rich text" (default) or "Plain text". (`settings.md` gets this row.)
- **Replies:** every reply starts in the default mode, also a reply to a Message that has no HTML part (owner, RT5). The per-message toggle switches it. There is no "Reply in plain text to plain-text messages" setting.
- **Rich to plain:** the text changes at once to its plain form (the same rule as the sent plain part): lists keep "- " and "1. ", quotes keep "> ", links become "text <address>", code keeps its backticks. Inline images move to the file tray as files. Toast "Formatting removed" · Undo (Z). Undo gives back the rich text exactly. No dialog: it can be undone.
- **Plain to rich:** the text stays as it is; Hyperbox does not read Markdown in text that was already there. New typing formats again. A person who wants the old text formatted can select it, cut it and paste it (Markdown on paste).
- Toggling back and forth with no edits between gives back the exact rich text (the last rich document is kept until the next edit).
- In plain-text mode the toolbar shows only "Plain text" (on); the format buttons are hidden, not disabled.
- Plain-text mode sends `text/plain; charset=utf-8` only, with no HTML part. The CTO decides line wrapping (`format=flowed` or not) in the ADR.

## Replies and forwards

The quote is still folded behind "… Show quoted text" (`compose.md` C2).

- **Rich reply to an HTML Message:** the quote is the original HTML inside a quote block, under the quote line ("On Tue, 10 Nov 2026 at 09:41, Lina Haddad wrote:"). The quote keeps its layout (tables, the sender's colors), as Gmail and Apple Mail do, but goes through the sanitizer's **active-content** pass: no scripts, event handlers, forms, iframes or `base`. Remote images in it stay as references in the sent mail (they were in the original), and the composer loads them only by the reader's rule ("Block remote images"). (Question RT6.)
- The HTML quote is one block in the editor. It cannot be edited inside, because Qt rich text cannot edit real HTML mail (ADR 0007). It has "Remove quote" and "Edit quote". "Edit quote" turns it into editable text with the formatting set (the paste sanitizer) and says so: toast "The quote is now plain formatting" · Undo.
- To quote only a part: select text in the Message in the reader and press R (or Reply): the reply starts with that text as an editable quote block, and the full quote is not added. (This adds a step to `compose.md` C2.)
- **Rich reply to a plain-text Message:** the quote is a quote block with the text, its line breaks kept and its URLs as links. Lines that already start with "> " become nested quote levels (up to 3).
- **Plain reply (plain-text mode):** the quote is "> " lines, as today (`compose.md`). From an HTML Message, the quote uses the sender's text part if there is one; if not, the HTML's plain form.
- **Forward, rich:** the forwarded Message block ("Forwarded message", sender, date) holds the original HTML the same way as a quote, with its files in the tray (C6). **Forward, plain:** its text, as today.
- A mode change between Reply and Forward (C2) keeps the person's own text and formatting.

## Inline images

Today every file is an attachment (`compose.md` C6, HB-151). With rich text:

- **Paste image data** (a screenshot, a copied image) into the text in rich mode: the image goes into the text at the caret, at most the text width, and a file copy goes into the Draft (as HB-151 copies files). In plain-text mode it is a file in the tray, as today.
- **Drop and "Attach files":** unchanged. They add files to the tray, by the one drop rule of C6. A drop never splits into two zones that do different things (the HB-151 research found that weak in Gmail).
- **Move between text and tray:** an image file in the tray has "Put in text" in its menu; an inline image has "Make attachment". (Question RT7.)
- An inline image has: a focus ring when selected (click, or arrows over it), Delete or Backspace removes it (Undo with Ctrl Z), "Make attachment", "Preview" (Space; the previewer of `attachments.md`), and alt text from the file name. No resize or crop in this task; it is sent at its own size with `max-width: 100%`.
- Inline images count toward the provider limit with the files (C6 "Sizes, the limit and Send"), and the limit banner names them.
- Sent: the image is a `cid:` part in a `multipart/related` with the HTML. The plain part has "[image: screenshot.png]" where it was.

## Drafts

- The Draft keeps the document with its formatting: the editor state as sanitized HTML, the mode (rich or plain), the inline images and the caret position. The HB-062 rules do not change: a local save 1 s after the last key (750 ms deadline today), and at once on close, send and quit; kill -9 loses at most 1 s.
- The server copy (APPEND) is the same MIME as a send, so another client opens it with its formatting.
- **Undo history** is not kept across a restart. A reopened Draft starts with an empty undo history.
- **Imported Drafts** (written in another client, with their own HTML): they open in rich mode through the paste sanitizer. If the sanitizer removed something (a table, colors), the composer status says "Some formatting from the other app is not kept". The server copy is not changed until the person edits, as HB-062 says.
- A Draft that was rich before this feature (none exists: the MVP wrote plain text) needs no migration. Old plain Drafts open in plain-text mode.

## The sent Message (MIME)

- **Rich mode:** `multipart/alternative` with `text/plain` first and `text/html` second. With inline images, the HTML part is a `multipart/related` with its `cid:` images. With files, all of this is inside `multipart/mixed`. UTF-8.
- **The HTML part:** small and plain. Only the elements of the formatting set, a few inline styles where clients need them (a left border on quotes, a monospace font on code), no classes, no `style` block, no fonts, no colors, no remote resources, no tracking. Without colors, the recipient's client shows it in its own theme, light or dark. The HTML part is built from the document by Hyperbox, never typed by the person.
- **Plain-text mode:** `text/plain` only.
- **The plain part** of a rich Message reads well alone, in classic mail style:

| In the editor | In the plain part |
| --- | --- |
| Bold | `*bold*` |
| Italic | `_italic_` |
| Strikethrough | `~~struck~~` |
| Link | `text <https://example.com>`; just the address when the text is the address (no repeat) |
| Mail link | `name@example.com` |
| Bulleted list | `- item`, each level 2 more spaces |
| Numbered list | `1. item`, the real numbers, each level 3 more spaces |
| Quote | `> ` before each line; nested quotes `> > ` |
| Inline code | `` `code` `` |
| Code block | the lines between ```` ``` ```` fences, unchanged |
| Heading | the text on its own line, a blank line after; level 1 also in its own words (no capitals added) |
| Inline image | `[image: name.png]` |
| HTML quote (reply) | the quote line, then the original's text part (or the HTML's plain form) with `> ` |

(Question RT8: classic marks or no marks at all.)

## Signatures

Signatures are not in the MVP (`product/decisions.md`). When they come (a later task, question RT9), they use this editor and this formatting set: rich, with a plain form; a small inline image (a logo) only from a file, never a remote address. In the plain part a signature starts with the standard "-- " line. In plain-text mode the plain form is used. A pasted signature from another app goes through the paste sanitizer.

## States

| State | What the person sees |
| --- | --- |
| **Empty** | The placeholder ("Write a message" today; reply: unchanged). The toolbar (if shown) has every button enabled: a format chosen in an empty line applies to the next typing. |
| **Typing** | Formats apply as the pattern completes. No flash, no layout jump. |
| **Selection** | Toolbar buttons show on, off or mixed. |
| **In code** | Bold, italic, strike, link and the headings are disabled, tooltip "Not available in code". |
| **Link Popover** | Insert; edit; the field error "Enter a web or mail address." |
| **Long mail** (2,000 lines, a long thread quote) | Typing and caret moves stay within one frame (4.17 ms at 240 Hz). The toolbar stays in place; the text scrolls under it. Formatting a whole long selection has no visible wait. |
| **Large paste, slow** (over 200 KB of HTML) | The paste is cleaned off the GUI thread. The caret area shows a quiet "Pasting…" after `delay-spinner`; the person can keep scrolling, and a key press waits for the paste. Esc cancels the paste. |
| **Very large paste** (over 5 MB of HTML, or over 500,000 characters) | Hyperbox pastes plain text (no formatting), and the status says "Pasted as plain text: the formatting was too large to keep." Ctrl Z removes it. |
| **Paste that cannot be read** (broken HTML the sanitizer refuses) | Hyperbox pastes the clipboard's plain text, status "Pasted as plain text." If there is no text: nothing pastes, status "Could not paste this content." The Draft is never broken by a paste. |
| **Paste of only removed content** (a remote image, a form) | Nothing pastes; status "Nothing to paste: remote images are not added. Save the image and attach it." (remote image case). |
| **Offline** | No difference: nothing in the editor uses the network. Links are not checked. |
| **Draft not saved** | As `compose.md` C7. The formatting is part of the next save. |
| **Send: the MIME build fails** | The Message is not sent and stays a Draft. Error toast "Not sent: Hyperbox could not build the message." with "Open draft". |
| **Plain-text mode** | The footer label "Plain text"; the toolbar shows only the switch. |
| **Imported Draft lost formatting** | The status line "Some formatting from the other app is not kept". |
| **Reduced motion, compact** | No motion for auto-format (it is instant everywhere). Toolbar in compact: the short row with "More formatting". |

## Accessibility

- The text has the accessible name "Message text" (sheet) or "Reply text" (inline). Headings, list items, quotes, links and code are exposed as such where Qt's text accessibility allows; the CTO's ADR lists what Orca reads and any gap.
- The toolbar is one Tab stop with the role "Formatting toolbar"; Left and Right move between buttons; each button is a toggle with its name and state ("Bold, pressed").
- F6 moves between areas: text, toolbar (when shown), file tray, footer. Esc in the toolbar goes back to the text.
- Polite announcements: an auto-format names the result once ("Bulleted list", "Heading 1", "Link"); its undo says "Formatting undone"; a mode switch says "Plain text mode" or "Rich text mode"; a large paste says "Pasted as plain text".
- Every action works with the keyboard alone: format, link (Ctrl K, Popover fields, Enter), image ("Make attachment" from the focused image's menu, Shift F10 or the Menu key).
- Text in every format meets AAA (7:1) in every theme; code and quotes have a non-color mark too (monospace, the left bar).

## Success measures

- **Clean paste and send:** 0 sent HTML parts (and 0 Drafts) that contain a script, an event handler, a form, an iframe, a `javascript:` link or a remote resource from a paste. A fuzz-style test feeds random and hostile HTML (and real pastes from Google Docs, Word, LibreOffice, Gmail, Firefox and Chromium pages, saved as fixtures) and checks the result.
- **Paste matches what was seen:** the fixture pastes keep bold, italic, lists, links and headings that the source showed, and show no text that the source hid.
- **Undo:** one Ctrl Z after any auto-format gives back the typed characters, in 100% of the shortcut table rows (a QML test types each row).
- **Never lost:** kill -9 while typing formatted text loses at most 1 s of typing and no formatting of saved text (the HB-062 test with formatting).
- **Readable everywhere:** for a fixture Message with every format, the plain part matches the table above, and the HTML part shows correctly in Hyperbox's reader and in saved renders of the major clients' rules (the CTO picks the method in the ADR).
- **Fast:** a keystroke in a 2,000-line Draft fits one frame at 240 Hz; a 200 KB HTML paste never blocks the GUI thread for more than one frame.
- **Keyboard-only journey:** the PM writes a Message with a heading, a list, a link and a code block, pastes a web page, switches to plain text and back, and sends, with no pointer.

## Out of scope

- Underline (unless RT1), colors, highlight, fonts, sizes, alignment, sub- and superscript, horizontal rules, tables in the composer, task lists, footnotes.
- A Markdown source view or raw HTML editing. Sending Markdown as the plain part's format (it uses classic marks).
- Image resize, crop and image links; remote images in the composer; link previews.
- Spell check and grammar (a separate task), templates and snippets, emoji picker, mail merge.
- Read receipts and tracking of any kind (never).
- Signatures (until RT9), encrypted or signed mail.
- Right-to-left controls (question 11 in the "Questions for the owner" project item); right-to-left text itself types and sends as the desktop's input gives it.

## Artboards for the Designer

Every one in ComposeSheet and InlineReply, wide and compact, every theme:
- **RichToolbar**: hidden, shown, compact with "More formatting", button states (on, mixed, disabled in code, focus, hover, pressed), the footer "Formatting" button.
- **RichText**: a Message with every format (headings, lists to level 3, quote, inline code, code block, links, inline image), the placeholder.
- **RichLink**: insert (selection), insert (no selection, two fields), field error, the link Popover (open, edit, remove).
- **RichPaste**: a clean paste from a web page, "Pasting…", "Pasted as plain text", "Nothing to paste".
- **RichPlainMode**: the footer label, the toolbar in plain mode, the "Formatting removed" toast.
- **RichReply**: an HTML quote (folded and open, Remove quote, Edit quote), a quote of a plain-text Message, a part quote from a selection, a rich forward.
- **RichImage**: an inline image (selected, focus, its menu), "Put in text" on a tray file.

## Engine needs (CTO)

- An ADR for the editor: the document model (Qt `TextArea` with `TextEdit.RichText` and a Rust model, or another way), Markdown shortcuts and their undo step, keys, accessibility, and the limits of Qt rich text.
- One sanitizer in Rust, off the GUI thread, with two passes: the paste pass (to the formatting set) and the active-content pass (quotes and forwards). Fuzz-style tests (`CLAUDE.md` builder self-check).
- The HTML to plain-text rule (the table above), shared by the sent plain part, plain-text mode and the plain quote.
- `hyperbox-mime`: `multipart/alternative`, `multipart/related` for inline images, the plain part; the `Draft` contract gets the document format and the mode (only the CTO changes contracts).
- Draft storage of the rich document and inline images (HB-062 rules), and the server copy as the sent MIME.
- Settings rows: "Write new messages in" and "Reply in plain text to plain-text messages"; the toolbar shown or hidden.

## Open questions for the owner

Owner decisions (2026-11-14), in place of the questions:
- RT1 Underline: out.
- RT2 Headings: two levels.
- RT3 Toolbar: hidden by default, the choice is remembered.
- RT4 Ctrl K: a link when text is selected, else the command palette.
- RT5 Plain replies: no special rule; every reply starts in the default mode.
- RT6 HTML quotes: keep the layout; remove active content only.
- RT7 Inline images: a pasted image goes in the text; drops stay files; "Put in text" and "Make attachment" move them.
- RT8 Plain part: classic marks (CTO, from the recommendation).
- RT9 Signatures: a separate task after HB-158 (CTO, from the recommendation).
- RT10 Default mode: rich text.
