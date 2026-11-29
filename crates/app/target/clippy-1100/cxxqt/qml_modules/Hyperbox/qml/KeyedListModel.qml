import QtQuick

// A ListModel that follows `entries` (each with a unique `entryKey`) in place: rows that stay
// keep their delegates, so the list neither jumps nor rebuilds on each change.
ListModel {
    property var entries: []

    onEntriesChanged: {
        const wanted = new Set(entries.map(row => row.entryKey))
        for (let i = count - 1; i >= 0; --i)
            if (!wanted.has(get(i).entryKey)) remove(i)
        for (let i = 0; i < entries.length; ++i) {
            const row = entries[i]
            if (i >= count) { append(row); continue }
            if (get(i).entryKey !== row.entryKey) {
                let found = i + 1
                while (found < count && get(found).entryKey !== row.entryKey) ++found
                if (found === count) { insert(i, row); continue }
                move(found, i, 1)
            }
            set(i, row)
        }
    }
}
