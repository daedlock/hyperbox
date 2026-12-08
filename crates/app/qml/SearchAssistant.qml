import QtCore
import QtQuick
import Hyperbox
import Hyperbox.Ui

// What the mail search field teaches and finishes (artboard Search popover). One popover under
// the field, only while it has focus, and only for one of three reasons: the word under the caret
// is empty (every filter in words, and the recent searches), a filter waits for its value (a
// picker), or a finished clause is not a query (the parser's message and the values that work).
// While you type a plain word it stays closed, so the results stay in view, and grey text
// finishes the word. The teach line shows the query text of what has the focus. The mail list
// never moves: the popover sits on top of it, and query errors never go to the list's footer.
QtObject {
    id: assistant

    required property SearchField field
    // The thread list: its query error, and `queryProblem` for a typed clause.
    required property var threads
    // The sidebar accounts: their folder rows are the Folder picker's folders.
    property var accounts: []

    readonly property var filterList: [
        { name: "from", label: qsTr("From"), icon: "people", syntax: "from:name" },
        { name: "to", label: qsTr("To"), icon: "send", syntax: "to:name" },
        { name: "subject", label: qsTr("Subject"), icon: "type", syntax: "subject:word" },
        { name: "in", label: qsTr("Folder"), icon: "folder", syntax: "in:inbox" },
        { name: "unread", label: qsTr("Unread"), icon: "mail", clause: "is:unread" },
        { name: "starred", label: qsTr("Starred"), icon: "star", clause: "is:starred" },
        { name: "attachment", label: qsTr("Attachment"), icon: "paperclip", clause: "has:attachment" },
        { name: "after", label: qsTr("Date"), icon: "calendar", syntax: "after:2026-01-31" },
        { name: "automated", label: qsTr("Automated"), icon: "sparkle", clause: "is:automated" }
    ]
    // Filters already in the query leave the row.
    readonly property var shownFilters: filterList.filter(f => !field.chips.some(c =>
        f.clause ? c === f.clause : c.startsWith(f.name + ":")))

    readonly property bool focused: field.input.activeFocus
    readonly property string text: field.text
    readonly property int caret: field.input.cursorPosition
    // The word under the caret: a key clause (`from:li`, `in:"Tra`) or a plain word.
    readonly property string word: text.slice(0, caret).match(/(-?[a-z]+:(?:"[^"]*"?|\S*)|[^\s"]*)$/)[0]
    readonly property int wordStart: caret - word.length
    readonly property int wordEnd: caret + text.slice(caret).match(/^\S*/)[0].length
    readonly property var typedKey: word.match(/^-?(from|to|subject|in|after|before|is|has):"?([^"]*)"?$/)

    // A filter that waits for its value (from a click on From…), and where its value starts.
    property string pendingKey
    property int pendingStart: 0
    readonly property string valueKey: pendingKey || (typedKey ? typedKey[1] : "")
    readonly property string valueText: pendingKey ? text.slice(pendingStart).trim() : typedKey ? typedKey[2] : ""
    readonly property var valueOptions: valueKey ? optionsFor(valueKey, valueText) : []

    // Esc closed the popover; it opens again on the next edit or focus.
    property bool dismissed: false
    // Enter finished the last clause: a query error may show.
    property bool committed: false

    readonly property string queryError: threads.searching ? threads.queryError : ""
    readonly property string problemToken: (queryError.match(/"([^"]+)"/) ?? [])[1] ?? ""
    readonly property int problemStart: problemToken ? text.indexOf(problemToken) : -1
    readonly property int problemEnd: problemStart >= 0 ? problemStart + problemToken.length : -1
    readonly property string problemKey: (problemToken.match(/^-?([a-z]+):/) ?? [])[1] ?? ""
    // An error waits for a finished clause: a space after it, or Enter.
    readonly property bool problemShown: queryError !== "" && (committed || /\s$/.test(text))
    readonly property var problemOptions: problemKey ? optionsFor(problemKey, "") : []

    readonly property string mode: !focused || dismissed || datePicker.active ? ""
        : problemShown && (word === "" || caret >= problemStart && caret <= problemEnd) ? "problem"
        : valueKey ? "options"
        : word === "" ? "filters" : ""
    readonly property var currentOptions: mode === "problem" ? problemOptions : valueOptions
    // The keyboard's item: none in the filters until ↓; the first option in a picker.
    property int kb: -1
    onModeChanged: kb = mode === "filters" ? -1 : 0
    onValueTextChanged: if (mode === "options") kb = 0
    readonly property int current: mode === "filters" ? kb : Math.min(kb, currentOptions.length - 1)

    readonly property bool queryEmpty: text.trim() === "" && field.chips.length === 0
    property Settings store: Settings {
        location: AppInfo.settingsFile
        category: "search"
        // The last three searches of this profile, newest first: [{ chips, text, names }].
        property string recent: "[]"
    }
    readonly property var recentSearches: {
        let list = []
        try { list = JSON.parse(store.recent) } catch (e) {}
        return Array.isArray(list) ? list.slice(0, 3) : []
    }
    readonly property var recentShown: mode === "filters" && queryEmpty ? recentSearches.map(r => ({
        words: (r.chips ?? []).map(c => field.chipWords(c)), text: r.text ?? "" })) : []

    // Grey text that finishes a plain word: a filter word, a person or a folder.
    readonly property var completion: {
        if (!focused || mode !== "" || pendingKey || word.length < 2 || word.includes(":") || caret !== text.length) return null
        const lower = word.toLowerCase()
        const filter = filterList.find(f => f.label.toLowerCase().startsWith(lower) && f.label.length > word.length)
        if (filter) return { rest: filter.label.slice(word.length), hint: qsTr("Filter"), filter: filter }
        const person = people(word).find(p => p.name.toLowerCase().startsWith(lower) || p.email.toLowerCase().startsWith(lower))
        if (person) {
            const shown = person.name.toLowerCase().startsWith(lower) ? person.name : person.email
            return { rest: shown.slice(word.length), hint: qsTr("From"), clause: "from:" + person.email, person: person }
        }
        const folder = folders().find(f => f.label.toLowerCase().startsWith(lower))
        if (folder) return { rest: folder.label.slice(word.length), hint: qsTr("Folder"), clause: folder.clause }
        return null
    }

    readonly property var teach: {
        if (mode === "filters") {
            const at = assist.teachIndex
            if (at >= shownFilters.length && at - shownFilters.length < recentSearches.length) {
                const r = recentSearches[at - shownFilters.length]
                return [qsTr("Same as"), (r.chips ?? []).concat(r.text ? [r.text] : []).join(" ")]
            }
            const f = shownFilters[Math.max(0, at)]
            return f ? [qsTr("Type it:"), f.clause ?? f.syntax] : ["", ""]
        }
        const option = currentOptions[current]
        if (option?.clause) return [mode === "problem" ? qsTr("Becomes") : qsTr("Same as"), option.clause]
        if (mode === "options") {
            if (valueText && !option) return [qsTr("Becomes"), valueKey + ":" + quoted(valueText)]
            const f = filterList.find(x => x.name === valueKey)
            return [qsTr("Type it:"), f ? f.clause ?? f.syntax : valueKey + ":" + (valueKey === "before" ? "2026-01-31" : "")]
        }
        return ["", ""]
    }

    function quoted(value) {
        return /[\s"]/.test(value) ? '"' + value.replace(/"/g, "") + '"' : value
    }
    function iso(d) {
        const pad = n => String(n).padStart(2, "0")
        return d.getFullYear() + "-" + pad(d.getMonth() + 1) + "-" + pad(d.getDate())
    }
    // Counts the people loads, so the bindings that ask for people ask again.
    property int peopleLoads: 0
    function people(value) {
        if (peopleLoads < 0) return []
        try { return JSON.parse(Composer.searchPeople(value)) } catch (e) { return [] }
    }
    function folders() {
        const seen = {}
        const out = []
        for (const a of accounts) for (const row of a.rows ?? []) {
            if (!row.folder || seen[row.folder]) continue
            seen[row.folder] = true
            out.push({ label: row.label, hint: row.folder !== row.label ? row.folder : "", icon: "folder",
                       account: a.tone ?? 0, clause: 'in:"' + row.folder.replace(/"/g, "") + '"' })
        }
        return out
    }
    function matches(label, value) {
        const lower = value.toLowerCase()
        return !lower || label.toLowerCase().split(/\s+/).some(w => w.startsWith(lower)) || label.toLowerCase().startsWith(lower)
    }
    // The values a key takes: [{ label, hint, icon | person, account, clause | pickDate, name, email }].
    function optionsFor(key, value) {
        if (key === "from" || key === "to") {
            return people(value).map(p => ({ label: p.label, hint: p.hint, person: true,
                clause: key + ":" + p.email, name: p.name, email: p.email }))
        }
        if (key === "in") {
            const roles = [["inbox", qsTr("Inbox"), "inbox"], ["sent", qsTr("Sent"), "send"], ["drafts", qsTr("Drafts"), "file"],
                ["archive", qsTr("Archive"), "archive"], ["starred", qsTr("Starred"), "star"], ["spam", qsTr("Spam"), "spam"],
                ["trash", qsTr("Trash"), "trash"]].map(r => ({ label: r[1], icon: r[2], clause: "in:" + r[0] }))
            return roles.concat(folders()).filter(o => matches(o.label, value)).slice(0, 5)
        }
        if (key === "after" || key === "before") {
            const today = new Date()
            const ago = n => new Date(today.getFullYear(), today.getMonth(), today.getDate() - n)
            const year = new Date(today.getFullYear(), 0, 1)
            const day = d => d.toLocaleDateString(Format.locale, "MMM d")
            const rows = key === "after"
                ? [[qsTr("Today"), today, day(today)], [qsTr("Last 7 days"), ago(7), qsTr("since %1").arg(day(ago(7)))],
                   [qsTr("Last 30 days"), ago(30), qsTr("since %1").arg(day(ago(30)))], [qsTr("This year"), year, qsTr("since %1").arg(day(year))]]
                : [[qsTr("Today"), today, qsTr("before %1").arg(day(today))], [qsTr("A week ago"), ago(7), qsTr("before %1").arg(day(ago(7)))],
                   [qsTr("A month ago"), ago(30), qsTr("before %1").arg(day(ago(30)))], [qsTr("This year"), year, qsTr("before %1").arg(day(year))]]
            const out = rows.map(r => ({ label: r[0], hint: r[2], icon: "clock", clause: key + ":" + iso(r[1]) }))
                .filter(o => matches(o.label, value))
            if (!value) out.push({ label: qsTr("Pick a date…"), icon: "calendar", pickDate: key })
            return out
        }
        if (key === "is") {
            return [["unread", qsTr("Unread"), "mail"], ["starred", qsTr("Starred"), "star"], ["automated", qsTr("Automated"), "sparkle"]]
                .map(r => ({ label: r[1], icon: r[2], clause: "is:" + r[0] })).filter(o => matches(o.label, value) || o.clause.startsWith("is:" + value))
        }
        if (key === "has") return [{ label: qsTr("Attachment"), icon: "paperclip", clause: "has:attachment" }]
        return []
    }

    // Puts `clause` in a chip and takes the text from `start` to `end` out of the field.
    function commit(clause, start, end, person) {
        if (person?.name) {
            const names = Object.assign({}, field.names)
            names[person.email.toLowerCase()] = person.name
            field.names = names
        }
        let rest = (text.slice(0, Math.max(0, start)) + text.slice(Math.max(start, end))).replace(/\s+/g, " ").trim()
        pendingKey = ""
        field.chips = field.chips.concat([clause])
        Analytics.count("search_filter", "button")
        field.text = rest ? rest + " " : ""
        field.input.cursorPosition = field.text.length
    }
    function pickFilter(filter, start, end) {
        if (filter.clause) {
            commit(filter.clause, start, end)
            return
        }
        const rest = (text.slice(0, start) + text.slice(end)).replace(/\s+/g, " ").trim()
        field.text = rest ? rest + " " : ""
        pendingStart = field.text.length
        pendingKey = filter.name
        field.input.cursorPosition = field.text.length
    }
    function pickOption(option) {
        const start = mode === "problem" ? problemStart : pendingKey ? pendingStart : wordStart
        const end = mode === "problem" ? problemEnd : pendingKey ? text.length : wordEnd
        if (option.pickDate) {
            datePicker.key = option.pickDate
            datePicker.start = start
            datePicker.end = end
            datePicker.active = true
            datePicker.item.open()
            return
        }
        commit(option.clause, start, end, option.person ? option : null)
    }
    // Enter on a value no option matches: the typed value, when the parser takes it.
    function commitTyped() {
        const clause = valueKey + ":" + quoted(valueText.trim())
        if (threads.queryProblem(clause) !== "") return false
        commit(clause, pendingKey ? pendingStart : wordStart, pendingKey ? text.length : wordEnd)
        return true
    }
    function pickRecent(index) {
        const r = recentSearches[index]
        if (!r) return
        field.names = Object.assign({}, field.names, r.names ?? {})
        field.chips = r.chips ?? []
        field.text = r.text ?? ""
        field.input.cursorPosition = field.text.length
        save()
    }
    function acceptCompletion() {
        const c = completion
        if (!c) return
        if (c.filter) pickFilter(c.filter, wordStart, wordEnd)
        else commit(c.clause, wordStart, wordEnd, c.person)
    }
    // Keeps this search on top of the recent ones.
    function save() {
        const chips = field.chips.slice()
        const typed = text.trim()
        if (!chips.length && !typed) return
        const names = {}
        for (const c of chips) {
            const m = c.match(/^-?(?:from|to):"?([^"]*)"?$/)
            if (m && field.names[m[1].toLowerCase()]) names[m[1].toLowerCase()] = field.names[m[1].toLowerCase()]
        }
        const key = JSON.stringify([chips, typed])
        const list = [{ chips: chips, text: typed, names: names }]
            .concat(recentSearches.filter(r => JSON.stringify([r.chips ?? [], r.text ?? ""]) !== key))
        store.recent = JSON.stringify(list.slice(0, 3))
    }

    // Each key goes here first; true when the popover or the completion used it.
    function keys(event) {
        const k = event.key
        const enter = k === Qt.Key_Return || k === Qt.Key_Enter
        if (k === Qt.Key_Escape) {
            if (mode !== "") { dismissed = true; return true }
            if (pendingKey) { pendingKey = ""; return true }
            return false
        }
        if (mode === "options" || mode === "problem") {
            const n = currentOptions.length
            if (k === Qt.Key_Down || k === Qt.Key_Up) {
                if (n) kb = (current + (k === Qt.Key_Down ? 1 : n - 1)) % n
                return true
            }
            if (enter || k === Qt.Key_Tab && event.modifiers === Qt.NoModifier) {
                if (n) { pickOption(currentOptions[current]); return true }
                if (mode === "options" && valueText.trim() !== "" && commitTyped()) return true
                if (enter) committed = true
                return k === Qt.Key_Tab
            }
            return false
        }
        if (mode === "filters") {
            const f = shownFilters.length, r = recentShown.length
            if (k === Qt.Key_Down) {
                if (kb < 0) kb = 0
                else if (kb < f && r) kb = f
                else if (kb >= f && kb < f + r - 1) kb += 1
                return true
            }
            if (k === Qt.Key_Up && kb >= 0) {
                kb = kb > f ? kb - 1 : kb === f ? 0 : -1
                return true
            }
            if (kb >= 0 && kb < f && (k === Qt.Key_Left || k === Qt.Key_Right)) {
                kb = Math.max(0, Math.min(f - 1, kb + (k === Qt.Key_Right ? 1 : -1)))
                return true
            }
            if (enter && kb >= 0) {
                if (kb < f) pickFilter(shownFilters[kb], wordStart, wordEnd)
                else pickRecent(kb - f)
                return true
            }
        }
        if (enter) committed = true
        return false
    }

    property list<QtObject> parts: [
        Binding { target: assistant.field; property: "pendingLabel"; value: assistant.filterList.find(f => f.name === assistant.pendingKey)?.label ?? "" },
        Binding { target: assistant.field; property: "completion"; value: assistant.completion?.rest ?? "" },
        Binding { target: assistant.field; property: "completionHint"; value: assistant.completion?.hint ?? "" },
        // In focus, the field marks a clause only once it is finished; out of focus, always.
        Binding { target: assistant.field; property: "problem"; value: assistant.problemShown || !assistant.focused ? assistant.queryError : "" },
        Binding { target: assistant.field; property: "problemStart"; value: assistant.problemStart },
        Binding { target: assistant.field; property: "problemEnd"; value: assistant.problemEnd },
        Connections {
            target: assistant.field
            function onTextChanged() { assistant.dismissed = false; assistant.committed = false }
            function onChipsChanged() { assistant.dismissed = false }
            function onCleared() { assistant.pendingKey = "" }
            function onPendingCancelled() { assistant.pendingKey = "" }
            function onCompletionAccepted() { assistant.acceptCompletion() }
        },
        Connections {
            target: Composer
            function onPeopleLoaded() { assistant.peopleLoads += 1 }
        },
        Connections {
            target: assistant.field.input
            function onAccepted() { assistant.save() }
            function onActiveFocusChanged() {
                if (assistant.field.input.activeFocus) {
                    assistant.dismissed = false
                    // Back in the field, a clause that is not a query is finished: show the fix.
                    if (assistant.queryError) assistant.committed = true
                    Composer.loadPeople()
                } else if (!assistant.datePicker.active) {
                    assistant.save()
                    assistant.pendingKey = ""
                }
            }
        },
        SearchAssist {
            id: assist
            field: assistant.field
            shown: assistant.mode !== ""
            // The reader and the sidebar take no focus on a click: the press takes it out.
            onPressedOutside: {
                assistant.dismissed = true
                assistant.field.input.focus = false
            }
            mode: assistant.mode
            filters: assistant.shownFilters
            recent: assistant.recentShown
            options: assistant.currentOptions
            problem: assistant.queryError
            currentIndex: assistant.current
            teachLead: assistant.teach[0]
            teachCode: assistant.teach[1]
            onFilterPicked: index => assistant.pickFilter(assistant.shownFilters[index], assistant.wordStart, assistant.wordEnd)
            onRecentPicked: index => assistant.pickRecent(index)
            onOptionPicked: index => assistant.pickOption(assistant.currentOptions[index])
        }
    ]
    readonly property SearchAssist popover: assist

    Component.onCompleted: {
        field.keyFilter = keys
        let names = {}
        for (const r of recentSearches) names = Object.assign(names, r.names ?? {})
        field.names = Object.assign(names, field.names)
    }

    // "Pick a date…": the kit's date picker under the field.
    property Loader datePicker: Loader {
        // A popup needs a window: the field's.
        parent: assistant.field
        property string key
        property int start
        property int end
        active: false
        sourceComponent: DateTimePicker {
            // The input, so the focus goes back into it when the picker closes.
            anchor: assistant.field.input
            allowPast: true
            dateOnly: true
            showSendSummary: false
            label: qsTr("Pick a date")
            confirmText: qsTr("Choose date")
            onAccepted: date => assistant.commit(assistant.datePicker.key + ":" + assistant.iso(date), assistant.datePicker.start, assistant.datePicker.end)
            onClosed: Qt.callLater(() => assistant.datePicker.active = false)
        }
    }
}
