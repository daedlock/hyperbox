# Fonts

Geist and Geist Mono, the faces of the Hyperbox UI design system, at the weights the tokens use
(400, 500, 600). From the official release `vercel/geist-font` v1.9.2
(https://github.com/vercel/geist-font/releases/tag/v1.9.2), unchanged. License: SIL Open Font
License 1.1, in `OFL.txt`.

`build.rs` puts every `.ttf` here into the `Hyperbox.Ui` resources; `hyperbox_ui::register_fonts()`
adds them to Qt's font database. The design references (`design/review/qml_diff.py`,
`design/review/build.py`) load the same files with `@font-face`, so both sides use one font.
