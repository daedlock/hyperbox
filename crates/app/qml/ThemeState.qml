import QtQuick
import Hyperbox.Ui
import Hyperbox

// The theme in use (docs/adr/0019): Mode (system, dark, light) picks the version; the theme (and,
// for the light version, an optional other theme) picks the colors. Hyperbox is Theme.qml's own
// Dark and Light; every other theme puts its two palettes in Theme.systemPalettes, so the
// system-dark and system-light ids (and their shadow images) serve every theme the engine makes.
// The editor's draft wins while the editor is open.
QtObject {
    id: state

    // QtCore Settings in Main.qml: { mode, theme, themeLight }.
    required property QtObject appearance

    readonly property var list: Themes.listJson ? JSON.parse(Themes.listJson) : []
    readonly property var desktopPalettes: DesktopTheme.palettesJson ? JSON.parse(DesktopTheme.palettesJson) : null
    readonly property bool desktopFound: DesktopTheme.origin !== ""
    // The version on show.
    readonly property string scheme: appearance.mode === "system" ? (DesktopTheme.dark ? "dark" : "light") : appearance.mode
    readonly property string activeId: scheme === "light" && appearance.themeLight !== "" ? appearance.themeLight : appearance.theme
    // The editor's draft: { dark: { palette }, light: { palette }, version }, or null.
    property var draft: null

    // A short result for a theme's card in Settings ("Saved", "Imported").
    signal result(string id, string text)

    // A theme by id as the picker and the editor read it: { id, kind, name, origin, theme?, dark,
    // light }, each version holding a `palette`. Null while the list is still loading.
    function entry(id) {
        if (id === "hyperbox")
            return { id, kind: "builtin", name: "Hyperbox", origin: qsTr("Built-in"),
                     dark: { palette: Theme._palettes.dark }, light: { palette: Theme._palettes.light } }
        if (id === "desktop")
            return { id, kind: "desktop", name: qsTr("Desktop"), origin: DesktopTheme.origin,
                     dark: { palette: desktopPalettes?.["system-dark"] ?? Theme._palettes.dark },
                     light: { palette: desktopPalettes?.["system-light"] ?? Theme._palettes.light } }
        return list.find(e => e.id === id) ?? null
    }

    // Puts the theme in use (or the draft) on Theme. Main runs it inside the ThemeStage fade.
    function applyNow() {
        if (draft) {
            Theme.systemPalettes = { "system-dark": draft.dark.palette, "system-light": draft.light.palette }
            Theme.current = "system-" + draft.version
            return
        }
        const e = activeId === "hyperbox" ? null : entry(activeId)
        if (!e) {
            Theme.current = scheme
            return
        }
        Theme.systemPalettes = { "system-dark": e.dark.palette, "system-light": e.light.palette }
        Theme.current = "system-" + scheme
    }

    // Runs a Themes op on its worker; `done(answer)` gets the JSON answer ({ error } on failure).
    property int _request: 0
    property var _pending: ({})
    function call(op, args, done) {
        const id = ++_request
        _pending[id] = done
        Themes.call(id, op, JSON.stringify(args ?? {}))
    }
    readonly property Connections _answers: Connections {
        target: Themes
        function onAnswered(request, json) {
            const done = state._pending[request]
            delete state._pending[request]
            if (done) done(JSON.parse(json))
        }
    }

    // The settings of releases before the theme engine: theme was system | dark | light.
    function migrate() {
        const old = appearance.theme
        if (old === "system" || old === "dark" || old === "light") {
            appearance.mode = old
            appearance.theme = old === "system" ? "desktop" : "hyperbox"
        }
    }
}
