import QtQuick
import Hyperbox.Ui

// Run by crates/app/tests/qml.rs. Banner, EmptyState, Toast and Skeleton: colors per state and
// theme (bundle.css), roles and keyboard, the toast's lifetime and pause, and motion scale 0.
// `busy` holds hyperbox-capture open until the timed checks end (at most 10 s).
Item {
    id: root

    // The timed checks that have not ended yet.
    // The timed checks, and the plain toast closing after its lifetime.
    property int pendingChecks: 3
    readonly property bool busy: pendingChecks > 0

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    function same(a, b) {
        return Qt.colorEqual(a, b)
    }
    function make(qml) {
        return Qt.createQmlObject("import QtQuick; import Hyperbox.Ui; " + qml, root)
    }
    // The first item under `item` (itself included) for which `pred` is true.
    function find(item, pred) {
        if (pred(item)) return item
        for (const child of item.children) {
            const found = find(child, pred)
            if (found) return found
        }
        return null
    }
    function buttons(item) {
        return Array.from(item.contentItem.children).filter(c => c.variant !== undefined)
    }

    property var banner
    property var toasts: ({})
    property var skeleton
    property var readerSkeleton
    readonly property string prettyText: "Couldn’t send: attachments are over Gmail’s 25 MB limit. Remove one and send again."
    property var pretty: []
    // Banners whose line before the last holds one word: the second pass must not run there.
    property var kept: []
    property var ticking

    // The last line of a wrapped text holds one word: it is no wider than the last word.
    function oneWordLastLine(text) {
        let lastWidth = -1
        const record = line => { if (line.isLast) lastWidth = line.implicitWidth }
        text.lineLaidOut.connect(record)
        text.forceLayout()
        text.lineLaidOut.disconnect(record)
        return text.lineCount >= 2 && lastWidth <= lastWord.advanceWidth + 0.5
    }
    TextMetrics {
        id: lastWord
        font.family: Theme.text.row.font.family
        font.pixelSize: Theme.text.row.font.pixelSize
        font.weight: Theme.text.row.font.weight
        text: "again."
    }
    function checkPretty() {
        let orphans = 0
        for (const b of pretty) {
            const label = find(b, i => i.objectName === "text")
            const greedy = make(`Label { width: ${label.width}; style: Theme.text.row; wrapMode: Text.WordWrap; text: "${prettyText}" }`)
            if (oneWordLastLine(greedy)) {
                orphans += 1
                check(!oneWordLastLine(label) && label.lineCount === greedy.lineCount,
                      `at ${label.width} px the banner moves a word down to its one-word last line, in ${greedy.lineCount} lines; got ${label.lineCount}`)
            } else {
                check(!oneWordLastLine(label), `at ${label.width} px the banner keeps its wrap`)
            }
            greedy.destroy()
            b.destroy()
        }
        check(orphans > 0, "some widths give a one-word last line without the second pass")
    }
    // The width of each line of a laid-out text.
    function lineWidths(text) {
        const widths = []
        const record = line => widths.push(Math.round(line.implicitWidth))
        text.lineLaidOut.connect(record)
        text.forceLayout()
        text.lineLaidOut.disconnect(record)
        return widths
    }
    // A long address or a one-word line before the last stays whole: the banner's lines are the
    // plain word wrap's lines.
    function checkKept() {
        for (const b of kept) {
            const label = find(b, i => i.objectName === "text")
            const plain = make(`Label { width: ${label.width}; style: Theme.text.row; wrapMode: Text.WordWrap; text: "${b.text}" }`)
            const [got, want] = [lineWidths(label), lineWidths(plain)]
            check(label.lineCount >= 2 && got.join() === want.join(),
                  `a ${b.width} px banner keeps whole words in "${b.text}": line widths ${got}, plain wrap ${want}`)
            plain.destroy()
            b.destroy()
        }
    }

    // The countdown label changes once a second in every motion setting: it starts at motion scale 0
    // and turns motion on after the first second.
    function countdown() {
        let labels = []
        let names = []
        ticking = make(`Toast { countdown: true; lifetime: 2000; message: "Sending in " + secondsLeft + "s" }`)
        ticking.secondsLeftChanged.connect(() => {
            labels.push(ticking.message)
            names.push(ticking.contentItem.Accessible.name)
            Theme.motionScale = 1
        })
        ticking.closed.connect(() => {
            check(JSON.stringify(labels) === JSON.stringify(["Sending in 1s", "Sending in 0s"]), "the label counts down each second once, got " + JSON.stringify(labels))
            check(names.every(n => n === ticking.announce), "screen readers hear the sentence only, got " + JSON.stringify(names))
            Theme.motionScale = 0
            ticking.destroy()
            root.pendingChecks -= 1
        })
        ticking.show()
    }

    Component.onCompleted: {
        for (const id of Theme.themes) {
            Theme.current = id
            // .hb-banner: surface-card with shadow-card; the tone colors the icon only.
            const tones = { "": [Theme.fgMuted, "image"], warning: [Theme.warning, "wifi-off"], danger: [Theme.danger, "alert"] }
            for (const tone in tones) {
                const b = make(`Banner { tone: "${tone}"; text: "Offline."; action: "Retry" }`)
                const icon = b.contentItem.children[0]
                check(same(icon.color, tones[tone][0]) && icon.name === tones[tone][1], `${id} banner "${tone}": icon ${icon.name} ${icon.color}`)
                check(same(b.contentItem.children[1].color, Theme.fg), `${id} banner "${tone}" text is fg`)
                check(same(b.background.color, Theme.surfaceCard) && b.background.level === Theme.shadow.card, `${id} banner "${tone}" is a card`)
                b.destroy()
            }
            // .hb-empty: a surface-selected tile with a 20 px fg-muted icon, a fg title, a fg-muted body.
            const e = make(`EmptyState { width: 420; title: "Inbox clear"; body: "Nothing new." }`)
            const [box, tile, title, body] = e.contentItem.children
            check(!box.visible && tile.visible, `${id} empty state shows the tile, not the box`)
            check(same(tile.color, Theme.surfaceSelected) && tile.width === 40 && tile.radius === Theme.radiusLg, `${id} empty state tile`)
            check(same(tile.children[0].color, Theme.fgMuted) && tile.children[0].size === 20, `${id} empty state icon`)
            check(same(title.color, Theme.fg) && same(body.color, Theme.fgMuted), `${id} empty state title and body colors`)
            e.destroy()
            // .hb-toast: surface-raised with shadow-popover, radius-xl. Its ghost button uses the
            // raised fills (.hb-toast scope), which Button gets from onCard: they must be equal.
            const t = make(`Toast { message: "Archived"; action: "Undo"; kbd: "Z" }`)
            const card = t.contentItem
            check(same(card.background.color, Theme.surfaceRaised) && card.background.level === Theme.shadow.popover && card.background.radius === Theme.radiusXl, `${id} toast is a raised popover surface`)
            const undo = buttons(card)[0]
            check(same(undo.hoverFill, Theme.surfaceRaisedHover) && same(undo.pressedFill, Theme.surfaceRaisedSelected), `${id} toast button hover and pressed fills are the raised ones`)
            t.destroy()
            // --skeleton: surface-selected by default.
            const s = make(`Skeleton { width: 400; lines: [50] }`)
            check(same(s.children.find(c => c.radius !== undefined).color, Theme.surfaceSelected), `${id} skeleton bar is surface-selected`)
            s.destroy()
        }
        Theme.current = "dark"

        // Banner: roles, the action buttons and their order, the signals.
        const danger = make(`Banner { tone: "danger"; text: "Couldn’t send."; action: "Retry"; secondaryAction: "Edit draft" }`)
        check(danger.Accessible.role === Accessible.AlertMessage && danger.Accessible.name === "Couldn’t send.", "a danger banner is an alert named by its text")
        const [edit, retry] = buttons(danger)
        check(edit.variant === "ghost" && retry.variant === "secondary" && edit.onCard && retry.onCard, "banner actions: ghost, then secondary, with card fills")
        check(edit.focusPolicy & Qt.TabFocus && edit.nextItemInFocusChain(true) === retry, "Tab moves from the secondary action to the action")
        let fired = []
        danger.secondaryActionClicked.connect(() => fired.push("secondary"))
        danger.actionClicked.connect(() => fired.push("action"))
        edit.clicked()
        retry.clicked()
        check(fired.join() === "secondary,action", "banner buttons send their signals, got " + fired)
        danger.destroy()
        const signin = make(`Banner { tone: "warning"; text: "Gmail sign-in expired."; action: "Sign in again"; primary: true }`)
        check(signin.Accessible.role === Accessible.StatusBar, "a warning banner is a status")
        check(buttons(signin)[1].variant === "primary" && !buttons(signin)[0].visible, "a primary action, and no secondary button without a secondary action")
        signin.destroy()
        // At motion scale 0 a hidden banner still fades (duration-exit), then takes no space.
        banner = make(`Banner { text: "Remote images are blocked."; action: "Load once" }`)
        check(banner.implicitHeight === 40, "a one-line banner is 40 px high, got " + banner.implicitHeight)
        banner.shown = false
        check(banner.visible, "a banner stays visible while it fades out")
        const hidden = make(`Banner { text: "Offline."; shown: false }`)
        check(!hidden.visible && hidden.implicitHeight === 0, "a banner made hidden takes no space and does not fade")
        hidden.destroy()

        // EmptyState: balanced body lines, actions, keyboard and roles.
        const empty = make(`EmptyState {
            width: 420; title: "Inbox clear"; body: "Nothing new since 09:41. New mail will show up here."
            actions: [{ label: "Search Gmail", icon: "globe", primary: true }, { label: "Clear search", kbd: "Esc", ghost: true }]
        }`)
        const emptyBody = empty.contentItem.children[3]
        check(emptyBody.lineCount === 2 && emptyBody.width < 280 && emptyBody.width === empty.bodyWidth, `text-wrap balance: 2 lines narrower than 280 px, got ${emptyBody.lineCount} lines at ${emptyBody.width} px`)
        const wide = make(`Label { width: ${empty.bodyWidth - 1}; style: Theme.text.row; wrapMode: Text.WordWrap; text: "${empty.body}" }`)
        check(wide.lineCount === 3, "the balanced width is the narrowest that keeps 2 lines")
        wide.destroy()
        check(empty.Accessible.role === Accessible.Grouping && empty.Accessible.name === "Inbox clear" && empty.Accessible.description === empty.body, "an empty state is a group named by its title")
        const row = empty.contentItem.children[5]
        const [search, clear] = Array.from(row.children).filter(c => c.variant !== undefined)
        check(search.variant === "primary" && search.icon.name === "globe" && clear.variant === "ghost" && clear.Accessible.description === "Esc", "empty state actions: variants, icon, shortcut")
        check(search.nextItemInFocusChain(true) === clear, "Tab moves between the empty state actions")
        let index = -1
        empty.actionClicked.connect(i => index = i)
        clear.clicked()
        check(index === 1, "an action sends its index, got " + index)
        empty.destroy()
        const bare = make(`EmptyState { width: 420; title: "Pick a thread"; body: "6 threads in Work, 1 unread." }`)
        check(!bare.contentItem.children[5].visible, "no action row without actions")
        bare.destroy()
        // Two actions stack when the pane is too narrow for them in a row.
        const narrow = make(`EmptyState {
            width: 240; title: "Inbox clear"
            actions: [{ label: "Compose", icon: "pencil", kbd: "C" }, { label: "Go to Unified Inbox", kbd: "G I", ghost: true }]
        }`)
        const stack = narrow.contentItem.children[5]
        check(stack.columns === 1 && stack.width <= narrow.availableWidth, `narrow: the actions stack inside the pane, got ${stack.columns} columns, ${stack.width} px`)
        narrow.width = 420
        check(stack.columns === 2, "wide: the actions sit in a row")
        narrow.destroy()
        // scene: the onboarding scene at rest, 132 px, in place of the tile, with the onboarding's
        // type and spacing (artboard MailOnboard inbox, folder and search).
        const scened = make(`EmptyState { width: 420; scene: "mail"; title: "Inbox clear"; body: "Nothing new."; actions: [{ label: "Compose" }] }`)
        const [sceneLoader, sceneTile, sceneTitle, sceneBody, , sceneActions] = scened.contentItem.children
        const art = sceneLoader.item
        check(sceneLoader.visible && !sceneTile.visible && art.kind === "mail" && art.mode === "rest" && art.cards, "the scene at rest, with mail cards, in place of the tile")
        check(art.width === 132 && art.height === 150 && sceneLoader.x === (scened.contentItem.width - 132) / 2, `132 × 150, centered, got ${art.width} × ${art.height} at ${sceneLoader.x}`)
        check(sceneTitle.y - sceneLoader.y - sceneLoader.height === 16 && sceneBody.y - sceneTitle.y - sceneTitle.height === 6
              && sceneActions.y - sceneBody.y - sceneBody.height === 20, "16 px to the title, 6 to the body, 20 to the actions")
        check(sceneTitle.style === Theme.text.title && sceneBody.style === Theme.text.body, "the onboarding's title and body type")
        scened.scene = "empty"
        check(!sceneLoader.item.cards, "no search results: the empty box alone")
        scened.destroy()

        // Toast: a short life closes it; hover or focus pauses it; the action closes it.
        toasts.plain = make(`Toast { lifetime: 200; message: "Archived"; action: "Undo"; kbd: "Z" }`)
        // A signal, not a timer: under load the exit fade can end late.
        toasts.plain.closed.connect(() => {
            root.pendingChecks -= 1
            toasts.plain.destroy()
        })
        toasts.hovered = make(`Toast { lifetime: 200; message: "Archived"; forceState: "hover" }`)
        toasts.focused = make(`Toast { lifetime: 200; message: "Archived"; action: "Undo"; kbd: "Z" }`)
        for (const name in toasts) toasts[name].show()
        const focusUndo = buttons(toasts.focused.contentItem)[0]
        focusUndo.forceActiveFocus(Qt.TabFocusReason)
        check(toasts.focused.paused, "focus on the action pauses the toast")
        const plainUndo = buttons(toasts.plain.contentItem)[0]
        check(plainUndo.Accessible.name === "Undo" && plainUndo.Accessible.description === "Z", "the toast action is named, with its shortcut")
        check(toasts.plain.contentItem.Accessible.role === Accessible.StatusBar && toasts.plain.contentItem.Accessible.name === "Archived", "a toast is a status named by its message")
        const clicked = make(`Toast { message: "Archived"; action: "Undo" }`)
        clicked.open()
        let undone = false
        clicked.actionClicked.connect(() => undone = true)
        buttons(clicked.contentItem)[0].clicked()
        check(undone && !clicked.opened, "the action sends actionClicked and closes the toast")
        clicked.destroy()
        // The countdown: seconds left, and the line only with motion.
        const sending = make(`Toast { message: "Sending"; countdown: true }`)
        check(sending.lifetime === Theme.timing.durationUndoSend && sending.secondsLeft === 10, "undo send lasts duration-undo-send: 10 s left")
        sending.remaining = 0.55
        check(sending.secondsLeft === 6, "5.5 s left shows as 6 s, got " + sending.secondsLeft)
        const track = find(sending.contentItem.background, i => i.height === 2 && i.radius === 1)
        check(track && !track.visible, "at motion scale 0 the countdown line is hidden")
        sending.open()
        Theme.motionScale = 1
        check(track.visible, "with motion the countdown line shows")
        check(same(track.color, Theme.line) && same(track.children[0].color, Theme.fgMuted), "countdown track is line, progress is fg-muted")
        Theme.motionScale = 0
        sending.destroy()
        const archived = make(`Toast { message: "Archived"; countdown: false }`)
        check(archived.lifetime === Theme.timing.durationToastLife, "a toast lasts duration-toast-life")
        archived.destroy()
        // Screen readers hear a countdown toast once: one fixed sentence built from its lifetime.
        // The label, which changes every second, is hidden from them.
        const undoSend = make(`Toast { countdown: true; message: "Sending in " + secondsLeft + "s"; action: "Undo send" }`)
        undoSend.show()
        const sentence = "Sending. Undo is available for 10 seconds."
        const undoLabel = find(undoSend.contentItem, i => i.text === "Sending in 10s")
        check(undoSend.contentItem.Accessible.name === sentence, "a countdown toast says the fixed sentence, got " + undoSend.contentItem.Accessible.name)
        check(undoLabel && undoLabel.Accessible.ignored, "the countdown label is hidden from screen readers")
        undoSend.remaining = 0.55
        check(undoLabel.text === "Sending in 6s" && undoSend.contentItem.Accessible.name === sentence, "a new second changes the label, not what screen readers hear")
        undoSend.destroy()
        const fiveSeconds = make(`Toast { countdown: true; lifetime: 5000 }`)
        check(fiveSeconds.announce === "Sending. Undo is available for 5 seconds.", "the default sentence follows the lifetime")
        fiveSeconds.destroy()
        check(!find(toasts.plain.contentItem, i => i.text === "Archived").Accessible.ignored, "a toast without a countdown keeps its label for screen readers")

        // text-wrap: pretty: banners at many widths beside plain labels with the same width.
        for (let w = 300; w <= 616; w += 4)
            pretty.push(make(`Banner { width: ${w}; tone: "danger"; action: "Edit draft"; primary: true; text: "${prettyText}" }`))
        for (const w of [300, 320, 340])
            kept.push(make(`Banner { width: ${w}; tone: "danger"; action: "Retry"; text: "Could not send to quarterly-reports-distribution@finance.example.com again" }`))
        kept.push(make(`Banner { width: 170; text: "Unsubscribed Notifications" }`))
        // The line before the last is "side-filters": one word with a break after its hyphen.
        for (const w of [168, 172])
            kept.push(make(`Banner { width: ${w}; tone: "danger"; action: "Retry"; text: "Could not reach the server-side-filters again" }`))

        // Skeleton: hidden until delay-skeleton; bars are % of its width; still at motion scale 0.
        skeleton = make(`Skeleton { width: 400; lines: [42, 96] }`)
        check(skeleton.opacity === 0, "a skeleton is hidden before delay-skeleton")
        check(skeleton.Accessible.role === Accessible.StatusBar && skeleton.Accessible.name === "Loading", "a skeleton is a status named Loading")
        // ReaderSkeleton (LoadingEmptyKit, "Loading thread"): nothing before delay-skeleton, not
        // even its cards.
        readerSkeleton = make(`ReaderSkeleton { width: 600 }`)
        check(!readerSkeleton.visible, "the reader skeleton is hidden before delay-skeleton")
        check(readerSkeleton.Accessible.name === "Loading thread", "the reader skeleton is named Loading thread")
        late.start()
    }

    Timer {
        id: late
        interval: 350
        onTriggered: {
            // The banner's fade is an animator on the render thread: on a slow software renderer
            // (CI) it ends after this timer. A banner that never hides fails at the deadline.
            if (banner.visible) return restart()
            check(banner.implicitHeight === 0, "a hidden banner takes no space after its fade")
            banner.shown = true
            check(banner.visible && banner.opacity === 1, "a banner shows again at once")

            check(toasts.hovered.visible && toasts.hovered.remaining === 1, "hover holds the toast and its time")
            check(toasts.focused.visible, "focus on the action holds the toast")

            // The banners are laid out, and their second pass ran (Qt.callLater).
            checkPretty()
            checkKept()

            check(skeleton.opacity === 1, "a skeleton shows after delay-skeleton")
            check(readerSkeleton.visible, "the reader skeleton shows after delay-skeleton")
            const [subject, collapsed, open] = readerSkeleton.children.filter(c => c.visible !== undefined && c.implicitHeight > 0)
            const cardBars = find(open, c => c.barHeight !== undefined)
            const subjectBar = subject.children.find(c => c.radius !== undefined)
            check(subjectBar.width === 408, "the subject bar is 68% of the reader, got " + subjectBar.width)
            check(subject.lines.length === 1 && subject.barHeight === 14 && collapsed.implicitHeight === 12 + 8 + 8 + 8 + 12
                && open.implicitHeight === 14 + 4 * 8 + 3 * 10 + 14, `subject bar, then cards of 2 and 4 lines, got ${collapsed.implicitHeight} ${open.implicitHeight}`)
            check(same(cardBars.color, Theme.surfaceCardPressed) && same(open.color, Theme.surfaceCard) && collapsed.y === subject.height + 14,
                "card bars are --skeleton on a card, 14 px under the subject")
            const bars = skeleton.children.filter(c => c.radius !== undefined)
            check(bars[0].width === 168 && bars[1].width === 384 && bars[0].height === 8 && bars[0].radius === 4, `bars: 42% and 96% of 400 px, 8 px pills, got ${bars[0].width} ${bars[1].width}`)
            check(bars.every(b => b.opacity === 0.8), "at motion scale 0 the bars are still at 0.8")
            Theme.motionScale = 1
            check(bars.every(b => b.opacity === 1), "with motion the bars rest at 1 and pulse")
            motionOff.start()
        }
    }

    Timer {
        id: motionOff
        interval: 100
        onTriggered: {
            Theme.motionScale = 0
            settle.start()
        }
    }

    Timer {
        id: settle
        interval: 30
        onTriggered: {
            check(banner.implicitHeight === 40, "the banner is back at full height, got " + banner.implicitHeight)
            const bars = skeleton.children.filter(c => c.radius !== undefined)
            check(bars.every(b => b.opacity === 0.8), "when motion stops mid-pulse the bars go still at 0.8, got " + bars.map(b => b.opacity))
            toasts.hovered.destroy()
            toasts.focused.destroy()
            banner.destroy()
            skeleton.destroy()
            root.pendingChecks -= 1
            // After the motion checks above, which set the motion scale themselves.
            countdown()
        }
    }
    // The checks need about 2.7 s of animation time (the 2 s countdown and the fades). On CI's
    // software renderer frames are slow, and the animations and timers ran 6-7 s on half a core.
    // The limit catches a toast that never closes, not a slow one.
    Timer {
        running: true
        interval: 10000
        onTriggered: root.check(root.pendingChecks === 0, `the timed checks ended and the plain toast closed within 10 s; ${root.pendingChecks} open, banner hidden ${!root.banner?.visible}`)
    }
}
