.pragma library

// Scrolls the nearest Flickable that holds `item` so the item shows, before a test clicks it: a
// TestEvent click outside the view lands on nothing. Settings › Appearance is taller than the
// test window since the theme cards.
function reveal(item) {
    for (let p = item.parent; p; p = p.parent) {
        if (p.contentY === undefined || p.contentHeight === undefined) continue
        const y = item.mapToItem(p.contentItem, 0, 0).y
        if (y < p.contentY || y + item.height > p.contentY + p.height)
            p.contentY = Math.max(0, Math.min(y - p.height / 2, p.contentHeight - p.height))
        return
    }
}
