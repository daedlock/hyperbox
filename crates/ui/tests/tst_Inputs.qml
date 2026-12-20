import QtQuick
import QtTest
import Hyperbox.Ui

// Run by crates/app/tests/qml.rs. The input controls: real key presses (Space, Tab, arrows, Esc),
// focus, accessible roles and names, and the color of each state in every theme, against the rules
// in the Hyperbox UI bundle.css and the component READMEs.
Item {
    id: root

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    function same(a, b) {
        return Qt.colorEqual(a, b)
    }
    function find(item, test) {
        for (const child of item.children) {
            if (test(child)) return child
            const found = find(child, test)
            if (found) return found
        }
        return null
    }
    function ringOf(item) {
        return find(item, c => c.rings !== undefined && c.rings.length > 0 && c.rings[0].width !== 3)
    }
    function key(k) {
        check(events.keyClick(k, Qt.NoModifier, -1), "the key event was sent")
    }

    TestEvent { id: events }

    property int escapesPassedOn: 0
    property int searchCleared: 0
    property var activatedValues: []

    // In the middle of the window: a popup near a window edge is kept 8 px inside it.
    Column {
        anchors.centerIn: parent
        spacing: 12
        Keys.onEscapePressed: root.escapesPassedOn += 1

        Button { id: before; text: "Before" }
        Switch { id: sw; text: "Quiet mode" }
        Checkbox { id: cb; text: "Select thread" }
        Segmented {
            id: seg
            label: "Theme"
            options: ["System", { value: "dark", label: "Dark" }, "Light"]
            value: "dark"
            onActivated: v => root.activatedValues.push(v)
        }
        TextField {
            id: tf
            width: 320
            label: "Email address"
            hint: "Use your full address."
            placeholderText: "you@example.com"
            trailing: IconButton { id: show; size: "sm"; icon.name: "eye"; text: "Show password" }
        }
        SearchField {
            id: sf
            width: 396
            clearable: true
            kbd: "/"
            onCleared: root.searchCleared += 1
        }
    }

    Component.onCompleted: {
        colors()
        formStates()
        switchKeys()
        checkboxKeys()
        segmentedKeys()
        textFieldKeys()
        searchFieldKeys()
        // Segmented moves its thumb with a Behavior: check it after a frame.
        thumbCheck.start()
    }

    // Colors per state, in every theme.
    function colors() {
        for (const id of Theme.themes) {
            Theme.current = id
            // .hb-switch: control-off track; fg when on (mono, not accent); the knob is canvas.
            const off = Qt.createQmlObject('import Hyperbox.Ui; Switch { text: "A" }', root)
            const on = Qt.createQmlObject('import Hyperbox.Ui; Switch { text: "A"; checked: true }', root)
            check(same(off.trackColor, Theme.controlOff), `${id} switch off track is control-off`)
            check(same(on.trackColor, Theme.primary), `${id} switch on track is primary`)
            check(same(find(on, c => c.objectName === "knob").color, Theme.canvas), `${id} switch knob is canvas`)
            // .hb-check: control-off border and no fill; on: fg fill and border, fg-on-primary check.
            const boxOff = Qt.createQmlObject('import Hyperbox.Ui; Checkbox { text: "A" }', root)
            const boxOn = Qt.createQmlObject('import Hyperbox.Ui; Checkbox { text: "A"; checked: true }', root)
            check(boxOff.fill.a === 0 && same(boxOff.borderColor, Theme.controlOff), `${id} checkbox off: no fill, control-off border`)
            check(same(boxOn.fill, Theme.primary) && same(boxOn.borderColor, Theme.primary), `${id} checkbox on: primary fill and border`)
            // The check is an icon in a mark that fades with `on` (the mixed dash is the other mark).
            const checkOf = box => find(box.contentItem, c => c.name === "check")
            check(checkOf(boxOff).parent.opacity === 0 && checkOf(boxOn).parent.opacity === 1 && same(checkOf(boxOn).color, Theme.fgOnPrimary),
                  `${id} the check shows only when on, in fg-on-primary`)
            // .hb-seg__opt: fg-muted; fg when selected. The thumb is control-thumb on a surface-selected track.
            check(same(seg.background.color, Theme.surfaceSelected), `${id} segmented track is surface-selected`)
            check(same(find(seg, c => c.objectName === "thumb").color, Theme.controlThumb), `${id} segmented thumb is control-thumb`)
            const opts = options(seg)
            check(same(opts[1].contentItem.color, Theme.fg) && same(opts[0].contentItem.color, Theme.fgMuted),
                  `${id} the selected option is fg, the others fg-muted`)
            // .hb-field__box: line-strong border; accent-solid with focus; danger with an error, also with focus.
            const field = (extra) => Qt.createQmlObject(`import Hyperbox.Ui; TextField { label: "A"; hint: "h"; ${extra} }`, root)
            const rest = field(""), focus = field('forceState: "focus"'), error = field('error: "e"'), both = field('error: "e"; forceState: "focus"')
            check(same(rest.borderColor, Theme.lineStrong), `${id} field border at rest is line-strong`)
            check(same(focus.borderColor, Theme.accentSolid), `${id} field border with focus is accent-solid`)
            check(same(error.borderColor, Theme.danger) && same(both.borderColor, Theme.danger), `${id} field border with an error is danger, also with focus`)
            check(!focusHalo(rest).visible && focusHalo(focus).visible && focusHalo(both).visible
                  && focusHalo(focus).rings[0].width === 3 && same(focusHalo(focus).rings[0].color, Theme.accentSoft),
                  `${id} the 3 px accent-soft halo shows only with focus`)
            check(focusHalo(both).rings.length === 2 && same(focusHalo(both).rings[1].color, Theme.shadow.focus.rings[1].color),
                  `${id} an error with focus shows the shadow-focus rings`)
            check(same(message(rest).color, Theme.fgMuted) && same(message(error).color, Theme.danger), `${id} the hint is fg-muted, the error danger`)
            // .hb-search: surface-hover, no border; hover: control-off border; focus: accent-solid on canvas.
            const search = (extra) => Qt.createQmlObject(`import Hyperbox.Ui; SearchField { ${extra} }`, root)
            const sRest = search(""), sHover = search('forceState: "hover"'), sFocus = search('forceState: "focus"')
            check(same(sRest.background.color, Theme.surfaceHover) && sRest.background.border.color.a === 0, `${id} search at rest: surface-hover, no border`)
            check(same(sHover.background.border.color, Theme.controlOff), `${id} search on hover: control-off border`)
            check(same(sFocus.background.color, Theme.canvas) && same(sFocus.background.border.color, Theme.accentSolid), `${id} search with focus: accent-solid on canvas`)
            for (const o of [off, on, boxOff, boxOn, rest, focus, error, both, sRest, sHover, sFocus]) o.destroy()
        }
        Theme.current = "dark"
    }

    // Form control states (system README table; bundle.css .hb-switch, .hb-check, .hb-seg, .hb-field
    // rules for :hover, :active and disabled), in every theme.
    function formStates() {
        const make = (qml) => Qt.createQmlObject("import Hyperbox.Ui; " + qml, root)
        for (const id of Theme.themes) {
            Theme.current = id
            const made = []
            const m = (qml) => { const o = make(qml); made.push(o); return o }

            // Switch: hover and pressed take the hover track; pressed stretches the knob 14 → 18 px
            // toward its travel; disabled: line-strong off, fg-disabled on, label fg-disabled.
            const sw = (extra) => m(`Switch { text: "Quiet mode"; ${extra} }`)
            const knobOf = (s) => find(s, c => c.objectName === "knob")
            for (const st of ["hover", "active"]) {
                check(same(sw(`forceState: "${st}"`).trackColor, Theme.controlHover), `${id} switch off ${st}: control-hover track`)
                check(same(sw(`checked: true; forceState: "${st}"`).trackColor, Theme.primaryHover), `${id} switch on ${st}: primary-hover track`)
            }
            const offDown = sw('forceState: "active"'), onDown = sw('checked: true; forceState: "active"'), onRest = sw("checked: true")
            check(knobOf(offDown).width === 18 && knobOf(offDown).transform[0].x === 0, `${id} switch off pressed: an 18 px knob from the left`)
            check(knobOf(onDown).width === 18 && knobOf(onDown).transform[0].x === 10, `${id} switch on pressed: an 18 px knob moved 10 px, so its right edge stays`)
            check(knobOf(onRest).width === 14 && knobOf(onRest).transform[0].x === 14, `${id} switch on at rest: a 14 px knob moved 14 px`)
            const swOffDis = sw("enabled: false; forceState: \"hover\""), swOnDis = sw("enabled: false; checked: true")
            check(same(swOffDis.trackColor, Theme.lineStrong) && same(swOnDis.trackColor, Theme.fgDisabled), `${id} switch disabled: line-strong off, fg-disabled on, and no hover`)
            check(same(swOffDis.contentItem.children[1].color, Theme.fgDisabled) && same(sw("").contentItem.children[1].color, Theme.fg),
                  `${id} switch label: fg, fg-disabled when disabled`)

            // Checkbox: hover and pressed: control-hover border off, primary-hover fill on; disabled:
            // line-strong border off, fg-disabled fill on.
            const box = (extra) => m(`Checkbox { text: "Select thread"; ${extra} }`)
            for (const st of ["hover", "active"]) {
                const off = box(`forceState: "${st}"`), on = box(`checked: true; forceState: "${st}"`)
                check(off.fill.a === 0 && same(off.borderColor, Theme.controlHover), `${id} checkbox off ${st}: control-hover border`)
                check(same(on.fill, Theme.primaryHover) && same(on.borderColor, Theme.primaryHover), `${id} checkbox on ${st}: primary-hover fill`)
            }
            const boxOffDis = box('enabled: false; forceState: "hover"'), boxOnDis = box("enabled: false; checked: true")
            check(boxOffDis.fill.a === 0 && same(boxOffDis.borderColor, Theme.lineStrong), `${id} checkbox off disabled: line-strong border, no hover`)
            check(same(boxOnDis.fill, Theme.fgDisabled) && same(boxOnDis.borderColor, Theme.fgDisabled), `${id} checkbox on disabled: fg-disabled fill`)

            // Segmented: an option that is not selected turns fg on hover, and gets surface-pressed
            // behind it when pressed; the selected one does not change. The thumb has a control-off
            // ring; disabled: fg-disabled labels, the ring in line.
            const seg = (extra) => m(`Segmented { label: "Reply mode"; options: ["Reply", "Reply all"]; value: "Reply"; ${extra} }`)
            const hov = options(seg('forceState: "hover"; forceValue: "Reply all"'))
            check(same(hov[1].contentItem.color, Theme.fg) && hov[1].background.color.a === 0, `${id} segmented hover: fg label, no fill`)
            const act = options(seg('forceState: "active"; forceValue: "Reply all"'))
            check(same(act[1].contentItem.color, Theme.fg) && same(act[1].background.color, Theme.surfacePressed)
                  && act[1].background.radius === Theme.radiusMd - 2, `${id} segmented pressed: surface-pressed behind an fg label`)
            const selAct = options(seg('forceState: "active"; forceValue: "Reply"'))
            check(selAct[0].background.color.a === 0, `${id} segmented: pressing the selected option changes nothing`)
            const segDis = seg('enabled: false; forceState: "hover"; forceValue: "Reply all"')
            check(options(segDis).every(o => same(o.contentItem.color, Theme.fgDisabled)), `${id} segmented disabled: fg-disabled labels, no hover`)
            check(same(find(segDis, c => c.objectName === "thumb").border.color, Theme.line) && same(find(seg(""), c => c.objectName === "thumb").border.color, Theme.controlOff),
                  `${id} segmented: a control-off ring on the thumb, line when disabled`)

            // TextField: control-hover border on hover; an error stays danger; focus wins over hover.
            // Disabled: a surface box with a line border, everything fg-disabled.
            const field = (extra) => m(`TextField { label: "Server"; hint: "h"; icon: "mail"; placeholderText: "p"; ${extra} }`)
            check(same(field('forceState: "hover"').borderColor, Theme.controlHover), `${id} field hover: control-hover border`)
            check(same(field('forceState: "hover"; error: "e"').borderColor, Theme.danger), `${id} field hover with an error: danger border`)
            const dis = field('enabled: false; forceState: "hover"; error: "e"')
            const [disLabel, disBox, disHint] = dis.contentItem.children
            check(same(dis.borderColor, Theme.line) && same(disBox.background.color, Theme.surface), `${id} field disabled: a surface box with a line border`)
            check([disLabel.color, disHint.color, dis.input.color, find(dis, c => c.text === "p" && c.font !== undefined).color, find(dis, c => c.name === "mail").color]
                  .every(c => same(c, Theme.fgDisabled)), `${id} field disabled: label, hint, value, placeholder and icon are fg-disabled`)
            check(!focusHalo(field('enabled: false; forceState: "focus"')).visible, `${id} a disabled field shows no focus`)
            check(same(disBox.background.color, Theme.surface) && field("").contentItem.children[1].background.color.a === 0
                  && field("").contentItem.children[1].background.implicitHeight === Theme.controlMd,
                  `${id} field box: 32 px, transparent, surface when disabled`)

            for (const o of made) o.destroy()
        }
        Theme.current = "dark"
    }

    // Real pointer input: hover and press, with motion, so the state colors are instant in and eased
    // out (README "State colors"), and a press toggles on release.
    function pointerStates() {
        Theme.motionScale = 1
        const track = find(sw, c => c.objectName === "track")
        check(events.mouseMove(sw, 9, 9, -1, Qt.NoButton, Qt.NoModifier), "the pointer moves over the switch")
        check(sw.hovered && same(track.color, Theme.controlHover), "hover turns the track control-hover at once, got " + track.color)
        check(events.mousePress(sw, 9, 9, Qt.LeftButton, Qt.NoModifier, -1), "the switch is pressed")
        check(sw.down && same(track.color, Theme.controlHover) && !sw.checked, "pressed keeps the hover track; nothing changes before the release")
        check(events.mouseRelease(sw, 9, 9, Qt.LeftButton, Qt.NoModifier, -1), "the switch is released")
        check(sw.checked && same(track.color, Theme.primaryHover), "the release turns it on: the primary-hover track at once, got " + track.color)
        check(events.mouseMove(root, 1, 1, -1, Qt.NoButton, Qt.NoModifier), "the pointer leaves")
        check(same(sw.trackColor, Theme.primary) && !same(track.color, Theme.primary), "the track eases back to primary over duration-fast")
        sw.checked = false

        const opts = options(seg)
        check(events.mouseMove(opts[0], 5, 5, -1, Qt.NoButton, Qt.NoModifier), "the pointer moves over an option")
        check(opts[0].hovered && same(opts[0].contentItem.color, Theme.fg), "hover turns an option's label fg at once")
        check(events.mouseMove(tf.input, 5, 5, -1, Qt.NoButton, Qt.NoModifier), "the pointer moves over the field's input")
        check(tf.showHover && same(tf.borderColor, Theme.controlHover), "the field shows hover over its input too")
        check(events.mouseMove(root, 1, 1, -1, Qt.NoButton, Qt.NoModifier), "the pointer leaves")
        Theme.motionScale = 0
    }

    function options(segmented) {
        return Array.from(segmented.contentItem.children[1].children).filter(c => c.text !== undefined)
    }
    function focusHalo(field) {
        return find(field, c => c.rings !== undefined && c.radius !== undefined)
    }
    function message(field) {
        return field.contentItem.children[2]
    }

    function switchKeys() {
        check(sw.Accessible.role === Accessible.Switch && sw.Accessible.name === "Quiet mode", "the switch has the switch role and its label as name")
        check(sw.focusPolicy & Qt.TabFocus, "the switch takes Tab focus")
        before.forceActiveFocus(Qt.TabFocusReason)
        key(Qt.Key_Tab)
        check(sw.activeFocus && sw.visualFocus, "Tab moves from the button to the switch, with visual focus")
        check(ringOf(sw).visible, "the switch shows the focus ring on Tab focus")
        key(Qt.Key_Space)
        check(sw.checked, "Space turns the switch on")
        key(Qt.Key_Space)
        check(!sw.checked, "Space turns it off again")
        before.forceActiveFocus(Qt.MouseFocusReason)
        sw.forceActiveFocus(Qt.MouseFocusReason)
        check(sw.activeFocus && !ringOf(sw).visible, "a click does not show the focus ring")
        const hidden = Qt.createQmlObject('import Hyperbox.Ui; Switch { text: "Quiet mode"; hideLabel: true }', root)
        check(hidden.Accessible.name === "Quiet mode" && hidden.implicitWidth === 32, "a hidden label stays the accessible name; the switch is the 32 px track")
        hidden.destroy()
    }

    function checkboxKeys() {
        check(cb.Accessible.role === Accessible.CheckBox && cb.Accessible.name === "Select thread", "the checkbox has the check box role and its text as name")
        check(cb.implicitWidth === 14 && cb.implicitHeight === 14, "the checkbox is 14 × 14")
        sw.forceActiveFocus(Qt.TabFocusReason)
        key(Qt.Key_Tab)
        check(cb.activeFocus && ringOf(cb).visible, "Tab moves to the checkbox and shows its ring")
        key(Qt.Key_Space)
        check(cb.checked, "Space checks the checkbox")
        key(Qt.Key_Space)
        check(!cb.checked, "Space unchecks it")
    }

    function segmentedKeys() {
        const opts = options(seg)
        check(seg.Accessible.role === Accessible.Grouping && seg.Accessible.name === "Theme", "the segmented control is a named group")
        check(opts.every(o => o.Accessible.role === Accessible.RadioButton), "each option is a radio button")
        check(opts[1].Accessible.checked && !opts[0].Accessible.checked, "the selected option is checked for screen readers")
        check(opts[0].width === opts[1].width && opts[1].width === opts[2].width
              && opts[0].width === Math.max(...opts.map(o => o.implicitWidth)), "every option has the width of the widest")
        cb.forceActiveFocus(Qt.TabFocusReason)
        key(Qt.Key_Tab)
        check(opts[1].activeFocus && opts[1].visualFocus, "Tab lands on the selected option, not the first")
        check(ringOf(opts[1]).visible && !ringOf(opts[0]).visible, "the ring is on the selected option")
        key(Qt.Key_Right)
        check(seg.value === "Light" && opts[2].activeFocus && opts[2].visualFocus, "Right selects the next option and focus follows")
        key(Qt.Key_Right)
        check(seg.value === "System" && opts[0].activeFocus, "Right on the last option wraps to the first")
        key(Qt.Key_Left)
        check(seg.value === "Light", "Left wraps back to the last")
        key(Qt.Key_Up)
        check(seg.value === "dark" && opts[1].activeFocus, "Up selects the previous option; an object option gives its value")
        check(JSON.stringify(root.activatedValues) === JSON.stringify(["Light", "System", "Light", "dark"]),
              "each key emits activated with the new value, got " + JSON.stringify(root.activatedValues))
        key(Qt.Key_Tab)
        check(!opts.some(o => o.activeFocus) && tf.input.activeFocus, "Tab leaves the group: the other options are not in the Tab chain")
    }

    function textFieldKeys() {
        check(tf.input.Accessible.role === Accessible.EditableText, "the field's input is editable text")
        check(tf.input.Accessible.name === "Email address" && tf.input.Accessible.description === "Use your full address.",
              "the label is the accessible name and the hint the description")
        check(tf.input.activeFocus && tf.showFocus, "the field shows focus while its input has it")
        for (const k of [Qt.Key_A, Qt.Key_B]) key(k)
        check(tf.text === "ab", "typing goes into the field, got " + tf.text)
        check(!find(tf, c => c.text === "you@example.com" && c.font !== undefined).visible, "the placeholder hides when there is text")
        tf.error = "Not an address."
        check(tf.input.Accessible.description === "Not an address." && message(tf).text === "Not an address.", "an error replaces the hint")
        check(message(tf).Accessible.role === Accessible.AlertMessage, "an error is an alert for screen readers")
        key(Qt.Key_Tab)
        check(show.activeFocus, "Tab moves from the input to the trailing button")
        check(!tf.showFocus, "the field shows no focus while the trailing button has it")
        tf.error = ""
    }

    function searchFieldKeys() {
        // The clear button shows only while a query (text or a chip) is in the field.
        const clearOf = field => find(field, c => c.text === "Clear search")
        check(!clearOf(sf).visible, "no clear button without a query")
        const chipsOnly = Qt.createQmlObject('import Hyperbox.Ui; SearchField { clearable: true; chips: ["from:stripe"] }', root)
        check(clearOf(chipsOnly).visible, "a chip alone is a query: the clear button shows")
        chipsOnly.chips = []
        check(!clearOf(chipsOnly).visible, "with no chip and no text, the clear button hides")
        const notClearable = Qt.createQmlObject('import Hyperbox.Ui; SearchField { text: "fly" }', root)
        check(!clearOf(notClearable).visible, "a field that is not clearable shows no clear button")
        chipsOnly.destroy()
        notClearable.destroy()

        check(sf.input.Accessible.name === "Search mail" && sf.input.Accessible.description === "/", "the search input is named and names its shortcut")
        sf.input.forceActiveFocus(Qt.TabFocusReason)
        key(Qt.Key_Escape)
        check(root.escapesPassedOn === 1 && root.searchCleared === 0, "Esc with no query goes on to the window")
        key(Qt.Key_F)
        check(sf.text === "f" && sf.hasQuery, "typing makes a query")
        key(Qt.Key_Tab)
        const clear = find(sf, c => c.text === "Clear search")
        check(clear && clear.activeFocus && sf.showFocus, "Tab moves to the clear button; the field keeps its focus border (focus-within)")
        check(clear.Accessible.description === "Esc", "the clear button names Esc")
        sf.input.forceActiveFocus(Qt.TabFocusReason)
        key(Qt.Key_Escape)
        check(sf.text === "" && root.searchCleared === 1 && root.escapesPassedOn === 1, "Esc clears the query and is not passed on")
        check(!clear.visible, "the clear button hides when the query is empty")
    }

    Timer {
        id: thumbCheck
        interval: 50
        onTriggered: {
            const opts = options(seg)
            const thumb = find(seg, c => c.objectName === "thumb")
            check(thumb.x === opts[1].x && thumb.width === opts[1].width, "the thumb sits on the selected option, x " + thumb.x + " vs " + opts[1].x)
            // The pointer needs the final layout: during onCompleted the root is not sized yet.
            root.pointerStates()
        }
    }
}
