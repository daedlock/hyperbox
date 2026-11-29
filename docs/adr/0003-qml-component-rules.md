# 0003: QML component rules

Date: 2026-11-11. Status: accepted (owner: "only best practice; no hand-calculated x, y, w, h").

## Decision
Every component in `Hyperbox.Ui` follows these rules, so it stays correct at any window size, font and scale.

1. **Flexbox-style layouts; no absolute geometry.** Never `x`, `y`, or a `width`/`height` computed from
   other items (`x: a.x + a.width + 8`, `width: parent.width - 36`). The only exceptions: a modal or
   popup placed over the window, and the specific cases in rule 4.
   - Structure comes from `QtQuick.Layouts`: `RowLayout`, `ColumnLayout`, `GridLayout`, with `spacing`,
     `Layout.fillWidth`, `Layout.preferredWidth`, `Layout.minimumWidth`, `Layout.maximumWidth` and
     `Layout.alignment`. A fixed CSS column (`112px`) sets all three widths equal: when a row is short
     of space, Qt shrinks every item between its minimum and preferred width. An `auto` column sets
     `Layout.minimumWidth: implicitWidth`.
   - `Row`, `Column` and `Flow` positioners are fine for a simple sequence with one `spacing`. Use `Row`
     for the content of a control whose natural width comes from that sequence (icon + label): a
     layout rounds its implicit width up (68.16 px reported as 69), and the error adds up along a row.
   - Anchors only to fill or center (`anchors.fill`, `anchors.centerIn`) or to pin to one edge.
2. **Spacing is a property, not arithmetic.** CSS `padding` is the control's `padding`/`leftPadding`…;
   CSS `margin` around a background is `leftInset`…; CSS `gap` is `spacing`. A negative CSS margin is a
   negative `Layout.leftMargin`.
3. **Controls use the Qt Quick Controls pattern.** Build on `QtQuick.Templates` (`T.Control`, `T.Button`,
   `T.ItemDelegate`, `T.Pane`, `T.ToolTip`, `T.TextField`). Implicit size:
   `Math.round(Math.max(implicitBackgroundWidth + leftInset + rightInset, implicitContentWidth + leftPadding + rightPadding))`,
   and the same for height. A fixed control height (a token such as `controlMd`) is the background's
   `implicitHeight`. Rounding to the nearest pixel keeps borders sharp, as the browser's paint snapping
   does, and its error does not add up along a row (rounding up drifted two buttons by 1.6 px).
4. **Intrinsic sizes are fine.** An Icon is `size × size`; a dot is 8 px; a Shape's path uses its item's
   width and height; a separator is 1 px. These are sizes of a thing, not positions computed from others.
5. **Content rules may read sizes.** A rule that depends on content, such as "show the snippet only when the
   whole subject and 6ch of snippet fit", may compare implicit widths. It decides visibility only; the
   layout still places everything.
6. **Values come from tokens.** A CSS value that has no token (a 112 px sender column, a 6 px gap) is a named
   `readonly property` in the component, with a comment that names the CSS rule it copies.
7. **Lists:** a `ListView` delegate is full width; the row's CSS margin is its `leftInset`/`rightInset`.
8. **Nested layouts state their fill.** Qt gives a layout inside a layout `fillWidth` and `fillHeight`
   true by default, so it takes free space from its siblings. Every nested layout sets
   `Layout.fillWidth` and, in a column, `Layout.fillHeight` explicitly. A plain item keeps its implicit
   size and does not shrink when space runs out. A text that must shrink with an ellipsis but never grow
   (a CSS `min-width: 0` flex item) sets `Layout.fillWidth: true`, `Layout.minimumWidth: 0` and
   `Layout.maximumWidth: Math.ceil(implicitWidth)`. Qt layouts give whole-pixel widths, so a `Label`
   that can be cut (`elide` set) asks for `Math.ceil(implicitWidth)` (a text that fits is never cut by
   a fraction of a pixel); other text keeps its exact width. A flexible item's minimum rounds down
   (`Math.floor`). A content rule that tests a fit uses the same
   rounded values as the layout (measured: a 104.42 px subject got 104 px and was cut).
9. **Fonts bind by part.** Bind `font.family`, `font.pixelSize`, `font.weight` and
   `font.letterSpacing` from a style, as `Label` and `StyleMetrics` do. A whole-font assignment from a
   style (`font: Theme.text.body.font`) gives the default font in compiled QML. For a CSS `ch` value use
   `StyleMetrics.ch`, a property: a binding on a function call such as `advanceWidth("0")` does not
   re-run when the font changes.

## Why
Hand-computed positions broke twice in HB-017 (a `ListView` delegate lost its `x`; a line width depended on
arithmetic) and cannot follow window resizing, other fonts or the narrow layouts of P2. Layouts and control
paddings are what Qt Quick is built for, and they read like the CSS rules they copy.
