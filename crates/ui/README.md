# hyperbox-ui: the `Hyperbox.Ui` QML module

The kit that every Hyperbox screen is built from: the design tokens, the components, and the screen
parts. The components follow the Hyperbox UI design system (the claude.ai artifact; links in the root
`CLAUDE.md`).

```qml
import Hyperbox.Ui
```

## Layout of the crate

| Path | Content |
| --- | --- |
| `qml/foundation/` | `Theme` and `Icons` (generated, do not edit), and the base parts: `Label`, `StyleMetrics`, `Surface`, `BoxShadow`, `Rings`, `FocusRing`, `Separator`, `Format` (mail times and sizes). |
| `fonts/` | Geist and Geist Mono (SIL OFL 1.1), bundled; `hyperbox_ui::register_fonts()` loads them. |
| `qml/controls/` | Small parts used everywhere: `Button`, `IconButton`, `InlineAction`, `SearchField`, `TextField`, `Select`, `ColorSwatches`, `Switch`, `Segmented`, `Checkbox`, `Tooltip`, `Badge`, `Kbd`, `Spinner`, `Icon`, `Avatar`, `AccountMark`, `AccountName`, `Attachment` (the composer's 32 px chip), `AttachmentTile` (a file on a message, with its thumbnail), `TextLink`. |
| `qml/feedback/` | `Banner`, `EmptyState`, `Toast` (with countdown), `Skeleton`, `ProgressLine`. |
| `qml/preview/` | The in-app previewer (HB-142): `AttachmentPreview` (the modal) and its viewers `PreviewImage`, `PreviewPdf` (Qt PDF), `PreviewText`, `PreviewMedia` (Qt Multimedia), `PreviewMail`, and `PreviewCard` (every state that is not the file). |
| `qml/mail/` | Mail parts: `Rail`, `RailItem`, `ListPane`, `ThreadRow`, `ListEnd` (the list's end: older mail loading, or why no more rows come), `ReaderToolbar`, `ThreadHeader`, `MessageCard`, `ThreadFold` (a long thread's folded messages), `ReplyBar`. |
| `qml/screen/` | Screen parts: `AppFrame`, `ReaderPane`. |
| `shaders/` | GLSL sources, compiled with `qsb` at build time (the `BoxShadow` Gaussian). |
| `tests/` | QML tests (`tst_*.qml`), run by `cargo test`. |

Every `.qml` file under `qml/` registers itself (see `build.rs`); a file that starts with
`pragma Singleton` is a singleton. Type names are the file names, so they must be unique across folders.
A file sees only its own folder by default, so every component starts with `import Hyperbox.Ui`.

## Build a screen

A screen is an `AppFrame` with its panes left to right. Each pane brings its own width rule.

```qml
import QtQuick
import QtQuick.Layouts
import Hyperbox.Ui

AppFrame {
    Rail { current: "inbox" }
    ListPane { title: qsTr("Unified Inbox"); model: threads }
    ReaderPane {
        ThreadHeader { Layout.fillWidth: true; subject: "…" }
        MessageCard { Layout.fillWidth: true; from: "…"; body: [{ kind: "text", level: 0, text: "…", fold: 0 }] }
    }
}
```

`crates/app/qml/AppShell.qml` is the full Inbox screen.

## Rules

Every component follows `docs/adr/0003-qml-component-rules.md`. In short:

- Flexbox-style layouts (`RowLayout`, `ColumnLayout`, `GridLayout`), paddings, insets and spacing.
  No absolute `x`, `y`, `width`, `height`, except in a modal and the specific cases the ADR names.
- Controls build on `QtQuick.Templates` and use the Qt Quick Controls implicit-size pattern.
- Colors, sizes, radii, motion and type come from `Theme`. A CSS value with no token is a named
  property with a comment that names its CSS rule.
- Text is a `Label` with a `Theme.text.*` style. Fonts bind by part.
- Everything renders on the GPU (docs/adr/0002). Animations use render-thread animators where they
  can, and every duration is multiplied by `Theme.motionScale`.
- Every frame fits the display refresh (docs/adr/0004). Text is `Text.NativeRendering` (through
  `Label`). Lists reuse their delegates. After a change to text, lists or the render path, measure:
  `python3 tools/bench.py`.

## Conventions

| What | How |
| --- | --- |
| Variants and sizes | strings, as in the React components: `variant: "ghost"`, `size: "sm"` |
| States for the gallery | `forceState: "hover" \| "active" \| "focus"` draws a state without input |
| On a card | `onCard: true` uses the card hover and pressed fills, as CSS does inside `.hb-msg` |
| Actions | signals named for the action: `archiveClicked()`, `replyClicked()` |
| Icons | `icon.name` on buttons; `Icon { name: "archive" }` alone. Names come from `Icons.qml`. |
| Shortcuts | `kbd: "Shift R"`: shown in the tooltip and set as `Accessible.description` |
| Accessibility | every control sets `Accessible.role` and `Accessible.name`; icon-only controls need `text` |

## Add a component

1. Read its README, React code and CSS in the Hyperbox UI artifact (`components/<Name>/README.md`,
   `components/bundle.js`, `components/bundle.css`).
2. Write `qml/<folder>/<Name>.qml` by the rules above, with a short header comment and an example.
3. Add exact checks to `tests/tst_Controls.qml` where pixels cannot prove a rule (color tokens per state).
4. Run the checks:

```bash
python3 tools/hb.py check
python3 tools/hb.py qmltest tst_Controls
```

## Generated files

`qml/foundation/Theme.qml` comes from `crates/tokens/data/tokens.json` and `qml/foundation/Icons.qml`
from `crates/tokens/data/icons.js` (both copied from the Hyperbox UI artifact). After a token or icon
change:

```bash
cargo run -p hyperbox-tokens --bin hyperbox-gen-theme
```

`cargo test` fails when they are out of date.
