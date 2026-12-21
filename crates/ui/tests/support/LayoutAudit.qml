import QtQuick
import QtQuick.Layouts

// What looks broken in a window's layout, as "layout: <what>: <item> …" lines on the warning
// output: text wider than its box, controls the window cuts off, items of one layout on top of
// each other, parts squeezed to less than half their own width, parts that spill out of their
// card, and texts drawn on each other. A capture driver runs it before it saves, and a test
// checks the lines it returns:
//     LayoutAudit { id: audit }
//     const lines = audit.run(main, overlay)   // main: the window; overlay: its popup overlay
QtObject {
    id: audit

    function run(main, overlay) {
        const w = main.width
        const name = item => item.objectName || String(item).replace(/(_QMLTYPE_\d+|_QML_\d+)?\(0x[0-9a-f]+.*$/, "").replace(/^QQuick/, "")
        const path = item => {
            const out = []
            for (let p = item, n = 0; p && n < 4; p = p.parent, n++) out.unshift(name(p))
            return out.join(" › ")
        }
        const where = (item, r) => `${path(item)} (${Math.round(r.x)}, ${Math.round(r.y)} ${Math.round(r.width)}×${Math.round(r.height)})`
        const said = []
        const say = text => { if (!said.includes(text)) { said.push(text); console.warn("layout: " + text) } }
        const isText = item => item.text !== undefined && item.contentWidth !== undefined && item.wrapMode !== undefined && item.elide !== undefined
        const isControl = item => item.clicked !== undefined && item.text !== undefined
        const texts = []
        // `clip`: the part of the window the item can draw in (its clipping parents and the window).
        const walk = (item, clip, scrolls, card, layer) => {
            if (item === overlay) return // its popups are layers of their own
            if (!item || !item.visible || item.opacity === 0 || item.width <= 0 && item.height <= 0 && !(item.children?.length)) return
            const r = item.mapToItem(null, 0, 0, item.width, item.height)
            const shown = r.y + r.height > clip.top && r.y < clip.bottom && r.x + r.width > clip.left && r.x < clip.right
            if (shown && isText(item) && item.text !== "") {
                const label = `“${String(item.text).replace(/<[^>]+>/g, "").slice(0, 40)}”`
                if (item.wrapMode === Text.NoWrap && item.elide === Text.ElideNone && item.contentWidth > item.width + 1)
                    say(`text wider than its box: ${label} ${where(item, r)}, needs ${Math.ceil(item.contentWidth)}`)
                else if (item.wrapMode !== Text.NoWrap && item.contentWidth > item.width + 1)
                    say(`a word wider than its box: ${label} ${where(item, r)}, needs ${Math.ceil(item.contentWidth)}`)
                if (item.contentHeight > item.height + 2 && item.maximumLineCount > 1000)
                    say(`text taller than its box: ${label} ${where(item, r)}, needs ${Math.ceil(item.contentHeight)}`)
                if (item.truncated) say(`elided: ${label} ${where(item, r)}`)
                // Where the glyphs are, by the text's alignment.
                const cw = Math.min(item.contentWidth, item.elide === Text.ElideNone ? item.contentWidth : r.width)
                const ch = item.contentHeight
                const gx = r.x + (item.horizontalAlignment === Text.AlignHCenter ? (r.width - cw) / 2 : item.horizontalAlignment === Text.AlignRight ? r.width - cw : 0)
                const gy = r.y + (item.verticalAlignment === Text.AlignVCenter ? (r.height - ch) / 2 : item.verticalAlignment === Text.AlignBottom ? r.height - ch : 0)
                texts.push({ item: item, label: label, layer: layer, x: gx, y: gy, right: gx + cw, bottom: gy + ch, clip: clip })
            }
            if (shown && !scrolls && (isText(item) && item.text !== "" || isControl(item)) && (r.x + Math.min(r.width, item.contentWidth ?? r.width) > clip.right + 1 || r.x < clip.left - 1))
                say(`cut off at the side: ${where(item, r)}, can show ${Math.round(clip.left)}–${Math.round(clip.right)}`)
            if (shown && !isText(item) && item.implicitWidth > 40 && item.width < item.implicitWidth / 2 && item.width > 0)
                say(`squeezed: ${where(item, r)}, its own width is ${Math.round(item.implicitWidth)}`)
            // A card's content stays on the card (a Surface, or a filled, rounded Rectangle); a
            // focus ring draws around its control on purpose.
            if (/^(FocusRing|Rings)/.test(name(item))) return
            if (shown && card && (isText(item) && item.text !== "" || isControl(item) || item.border !== undefined && item.width > 0)
                    && (r.x + Math.min(r.width, item.contentWidth ?? r.width) > card.right + 1 || r.x < card.left - 1))
                say(`spills out of its card: ${where(item, r)}, the card is ${Math.round(card.left)}–${Math.round(card.right)}`)
            // Items of one layout or positioner never overlap (a control's own parts do).
            if (shown && item.spacing !== undefined && item.contentItem === undefined && item.background === undefined) {
                const kids = (item.children ?? []).filter(c => c.visible && c.opacity > 0 && c.width > 0 && c.height > 0)
                for (let a = 0; a < kids.length; a++)
                    for (let b = a + 1; b < kids.length; b++) {
                        const ka = kids[a], kb = kids[b]
                        const dx = Math.min(ka.x + ka.width, kb.x + kb.width) - Math.max(ka.x, kb.x)
                        const dy = Math.min(ka.y + ka.height, kb.y + kb.height) - Math.max(ka.y, kb.y)
                        if (dx > 1 && dy > 1) say(`overlap: ${path(ka)} and ${name(kb)} in ${name(item)} (${Math.round(dx)}×${Math.round(dy)})`)
                    }
                // A row given less than its minimum lays its items out past its end (a segmented
                // choice's last option out of its track). A negative margin moves an item out on purpose.
                if (/^Row(Layout)?$/.test(name(item)))
                    for (const kid of kids)
                        if (kid.x + kid.width > item.width + 1 - Math.min(0, kid.Layout.rightMargin) || kid.x < -1 + Math.min(0, kid.Layout.leftMargin))
                            say(`spills out of its row: ${path(kid)} (${Math.round(kid.x)}–${Math.round(kid.x + kid.width)} of ${Math.round(item.width)})`)
            }
            const inner = item.clip ? { left: Math.max(clip.left, r.x), right: Math.min(clip.right, r.x + r.width), top: Math.max(clip.top, r.y), bottom: Math.min(clip.bottom, r.y + r.height) } : clip
            const sideways = scrolls || item.flickableDirection !== undefined && item.contentWidth > item.width + 1
            // A Surface's content is in its last child; the shadows around it are not content. A
            // small round rectangle (an avatar with its account dot) is not a card.
            const isCard = item.level !== undefined && item.content !== undefined || item.radius > 0 && item.border !== undefined && item.color.a > 0 && item.width >= 100
            const inCard = isCard ? { left: r.x, right: r.x + r.width } : card
            const kids = item.level !== undefined && item.content !== undefined ? [item.children[item.children.length - 1]] : item.children ?? []
            for (const child of kids) walk(child, inner, sideways, inCard, layer)
        }
        // The window's content is one layer, and each popup another: a popup covers the page. (Qt
        // keeps the overlay in the content item.)
        const window = { left: 0, right: w, top: 0, bottom: main.height }
        walk(main.contentItem, window, false, null, main.contentItem)
        for (const popup of overlay?.children ?? []) walk(popup, window, false, null, popup)
        // Two texts never draw on each other (a placeholder shows only while its field is empty).
        for (let a = 0; a < texts.length; a++)
            for (let b = a + 1; b < texts.length; b++) {
                const ta = texts[a], tb = texts[b]
                if (ta.layer !== tb.layer) continue
                const dx = Math.min(ta.right, tb.right, ta.clip.right, tb.clip.right) - Math.max(ta.x, tb.x, ta.clip.left, tb.clip.left)
                const dy = Math.min(ta.bottom, tb.bottom, ta.clip.bottom, tb.clip.bottom) - Math.max(ta.y, tb.y, ta.clip.top, tb.clip.top)
                if (dx > 2 && dy > 2) say(`texts on each other: ${ta.label} ${path(ta.item)} and ${tb.label} ${path(tb.item)} (${Math.round(dx)}×${Math.round(dy)} at ${Math.round(Math.max(ta.x, tb.x))}, ${Math.round(Math.max(ta.y, tb.y))})`)
            }
        return said
    }
}
