import QtQuick
import Hyperbox

// The mail search (artboards Search and SearchEmpty): runs the query on this computer, then asks
// the servers, and keeps each account's server search state. AppShell makes one and keeps its
// inputs.
QtObject {
    id: mailSearch

    required property var threads
    property bool searchOnServer: true
    Component.onCompleted: threads.setSearchOnServer(searchOnServer)
    onSearchOnServerChanged: {
        if (threads) threads.setSearchOnServer(searchOnServer)
        if (searchOnServer && query) askServer.restart()
    }
    function settleSearch() {
        applySearch()
        if (searchOnServer) threads.searchServer()
        countSearch()
    }
    // The list pane: its search field, its list and the current row.
    required property Item pane
    required property string query
    required property real currentThread

    // Where the list was before the search, to go back to it when the search is cleared.
    property var searchReturn: null
    property string appliedQuery: ""
    function applySearch() {
        if (appliedQuery === query) return
        if (!threads.searching && query) {
            searchReturn = {thread: currentThread, offset: pane.listView.contentY - pane.listView.originY}
        }
        if (query) pane.currentIndex = -1
        appliedQuery = query
        threads.setQuery(query)
    }
    onQueryChanged: {
        runQuery.restart()
        if (query) askServer.restart()
        else askServer.stop()
    }
    readonly property var searchState: JSON.parse(threads.serverSearchJson || "{}")
    readonly property var searchAccounts: searchState.accounts || []
    readonly property var pendingSearch: searchAccounts.filter(a => a.state === "busy")
    readonly property var finishedSearch: searchAccounts.filter(a => a.state === "done")
    readonly property var failedSearch: searchAccounts.filter(a => a.state !== "done" && a.state !== "busy")
    // One usage count per query the person settled on (docs/adr/0026), not per key.
    property string countedQuery: ""
    function countSearch() {
        if (!query || query === countedQuery) return
        countedQuery = query
        Analytics.count("search", "search")
    }
    function searchNames(accounts) {
        if (accounts.length > 2) return qsTr("%1 accounts").arg(accounts.length)
        if (accounts.length === 2) return qsTr("%1 and %2").arg(accounts[0].name).arg(accounts[1].name)
        return accounts.length ? accounts[0].name : qsTr("mail servers")
    }

    property list<QtObject> parts: [
        Timer {
            id: runQuery
            interval: 0 // coalesce chip and field edits in the same input event
            onTriggered: mailSearch.applySearch()
        },
        Timer {
            id: askServer
            interval: 1000
            onTriggered: mailSearch.settleSearch()
        },
        Connections {
            target: mailSearch.pane.search.input
            function onAccepted() {
                askServer.stop()
                mailSearch.settleSearch()
            }
        },
        Connections {
            target: mailSearch.pane.search
            // "from:stripe " becomes a chip when the operator is finished with a space, if it is
            // a query; a clause that is not one stays text, and the search popover shows the fix.
            function onTextChanged() {
                const m = mailSearch.pane.search.text.match(/^(.*?)(-?[a-z]+:\S+) $/)
                if (m && mailSearch.threads.queryProblem(m[2]) === "") {
                    mailSearch.pane.search.chips = mailSearch.pane.search.chips.concat([m[2]])
                    mailSearch.pane.search.text = m[1]
                    Analytics.count("search_filter", "search")
                }
            }
            function onCleared() { mailSearch.pane.search.chips = [] }
        }
    ]
}
