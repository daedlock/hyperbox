# Mail pages, the reader and the composer

## Mail pages (litehtml, docs/adr/0022)
- Mail rendering has no Qt WebEngine. `MailDocument` (`crates/render`, QML module `Hyperbox.Render`) lays a mail out with litehtml (vendored in `crates/render/third_party`) and draws it as scene graph nodes. `MailPage.qml` wraps it with the reader's fade and background; `HtmlBody` shows a page in a card. The only WebEngine view is Proton's isolated human-verification login step, which never shows mail.
- What litehtml does not take: `:where()` and `:is()` with complex selectors (write plain selector lists), `break-spaces` (`pre-wrap`), `100vw` (`100%`), `details` semantics (the quote fold is CSS on `details.hb-quote[open]`; a click on its summary lays the page out again with ` open` on `id="hb-quote-N"`), web fonts, grid, transforms.
- Layout runs in one shared layout thread (`LayoutWorker`). Never lay out, parse or decode on the GUI thread, and never touch a page's `m_document` from another thread: a layout at a new width takes the document and its container to the worker and brings them back with its result.
- A result shows when its document, font, zoom, image policy and screen are still the page's, a late one too; one for another document is dropped. A width-only layout parses nothing, unless a media query answers otherwise at the new width or the document uses viewport units.
- The page takes the worker's result in its polish (`LayoutWorker::take`), not only from the queued `done`: during a window resize, a result sent as an event reached the page frames later. The bench's `resize` and `resize-pane` scenarios measure this lag.
- A page measures itself after each layout (`pageMeasured`).
- An image texture is made outside the atlas: an atlas texture has no mipmaps, and a mipmapped sampler reads it as black.
- Tests read the page through `probe(text)`, `ops()` (every draw in item coordinates), `selectText`, `selection()`.
- A blocked remote image draws nothing and asks nothing. One the user allowed goes through `ThreadReader.fetchImage` (reqwest, rustls, no redirects, 8 MiB).
- **Fidelity**: `tools/fidelity/run.py` (fetch, pages, render, compare) scores every public template against a reference render, worst first. Look at the pair and the page's `--dump` tree before you guess. Every litehtml patch is marked `Hyperbox:` with the mail that needed it (docs/adr/0022 lists them). A fix goes in litehtml when litehtml is wrong (heights, tables, align, direction), in `html.rs` when the page's CSS can say it, in the container when it is drawing or fonts.

## The reader
- A page that leaves the reader is kept while it is near: a card that opens above pushes the pages below far, and each page then loaded cold again when it closed. `MessageStack.farLife` sets how long a far page stays.

## PDF
- Never give Qt PDF's `PdfPageImage` a `PdfDocument` that can go while a page renders: its reader thread reads with no lock, and the Mac app crashed in `QImageReader::imageCount`. A tile shows a PDF through a plain `Image` on the file, else its cached PNG. The previewer still has this race.

## The composer
- Qt's `toHtml()` (and `getFormattedText`) does not keep a quote block or `<code>`. The composer's `RichTextFormatter` (Hyperbox.Ui, C++) writes and reads its own simple HTML, and the app's `compose::rich` turns it into the mail's parts. Never send `getText()` or `toHtml()` of the body.
- Qt's HTML reader gives `BlockQuoteLevel` to the first block of a `<blockquote>` only. `RichTextFormatter::normalize` reads a margin as a quote too.
