import QtQuick
import QtQuick.Layouts
import QtWebEngine
import Hyperbox
import Hyperbox.Ui

// Proton's human verification (API code 9001) in a modal over AddAccount. The page is loaded in
// an isolated off-the-record web view. Its injected listener captures the verification token
// that Proton's page posts and hands it back to the sign-in that waits for it.
Item {
    id: root

    // The Proton verification page to load, from AccountSetup.protonVerification.
    property string targetUrl: ""
    // The methods Proton accepts, for the copy under the title.
    property var methods: []
    // True once a token was posted (the first one wins).
    property bool finished: false
    property bool loaded: false
    property string failure: ""
    readonly property alias webView: web
    readonly property alias titleLabel: titleLabel
    readonly property alias cancelButton: cancelButton

    signal accepted(string token, string kind)
    signal cancelled()

    anchors.fill: parent
    focus: true
    Component.onCompleted: forceActiveFocus()

    onTargetUrlChanged: {
        finished = false
        loaded = false
        failure = ""
    }
    Keys.onEscapePressed: event => {
        event.accepted = true
        cancel()
    }

    function cancel() {
        if (!finished) cancelled()
    }
    function finish(token, kind) {
        if (finished || token === "") return
        finished = true
        accepted(String(token), String(kind || "captcha"))
    }
    function checkToken() {
        if (finished || targetUrl === "") return
        web.runJavaScript("(function(){var v=window.__hyperboxHv;return v?JSON.stringify(v):'';})()", function (result) {
            if (root.finished || !result) return
            let value
            try {
                value = JSON.parse(String(result))
            } catch (error) {
                return
            }
            if (value && value.token) root.finish(String(value.token), String(value.type || "captcha"))
        })
    }
    function allowedNavigation(request) {
        if (!request.isMainFrame) return true
        const url = String(request.url)
        if (url === root.targetUrl) return true
        const current = String(web.url)
        if (current === "" || current === "about:blank") return true
        return url === "https://verify.proton.me" || url.startsWith("https://verify.proton.me/")
            || url.startsWith("https://verify.proton.me?") || url.startsWith("https://verify.proton.me#")
    }

    Rectangle {
        anchors.fill: parent
        color: Theme.scrim
    }

    Surface {
        id: card
        anchors.centerIn: parent
        width: Math.min(parent.width - 32, 640)
        height: Math.min(parent.height - 32, 720)
        level: Theme.shadow.popover
        radius: Theme.radiusXl
        color: Theme.surfaceRaised

        ColumnLayout {
            anchors.fill: parent
            anchors.margins: 20
            spacing: 12

            RowLayout {
                Layout.fillWidth: true
                spacing: 12
                Label {
                    id: titleLabel
                    Layout.fillWidth: true
                    style: Theme.text.title
                    text: qsTr("Verify it's you")
                    elide: Text.ElideRight
                }
                Button {
                    id: cancelButton
                    text: qsTr("Cancel")
                    variant: "ghost"
                    size: "sm"
                    onClicked: root.cancel()
                }
            }
            Label {
                Layout.fillWidth: true
                style: Theme.text.body
                color: Theme.fgMuted
                wrapMode: Text.Wrap
                text: qsTr("Proton asked for a quick human verification before signing in. Complete it below.")
            }

            Rectangle {
                Layout.fillWidth: true
                Layout.fillHeight: true
                Layout.minimumHeight: 240
                radius: Theme.radiusMd
                color: Theme.surface
                border.width: 1
                border.color: Theme.line
                clip: true

                WebEngineView {
                    id: web
                    anchors.fill: parent
                    anchors.margins: 1
                    url: root.targetUrl
                    backgroundColor: Theme.surface
                    Component.onCompleted: {
                        web.profile = verifyProfilePrototype.instance()
                        const capture = WebEngine.script()
                        capture.name = "hyperboxProtonVerification"
                        capture.sourceCode = root.captureCode
                        capture.injectionPoint = WebEngineScript.DocumentCreation
                        capture.worldId = WebEngineScript.MainWorld
                        capture.runsOnSubFrames = false
                        web.userScripts.insert(capture)
                    }
                    onLoadingChanged: function (loadRequest) {
                        if (loadRequest.status === WebEngineView.LoadFailedStatus) {
                            root.failure = qsTr("Proton's verification page did not load. Check your connection and try again.")
                        } else if (loadRequest.status === WebEngineView.LoadSucceededStatus) {
                            root.loaded = true
                            root.failure = ""
                        }
                    }
                    onNavigationRequested: function (request) {
                        if (!root.allowedNavigation(request))
                            request.reject()
                    }
                }
                Label {
                    anchors.centerIn: parent
                    width: parent.width - 48
                    horizontalAlignment: Text.AlignHCenter
                    wrapMode: Text.Wrap
                    visible: root.failure !== ""
                    color: Theme.fgMuted
                    style: Theme.text.body
                    text: root.failure
                }
                Label {
                    anchors.centerIn: parent
                    visible: !root.loaded && root.failure === ""
                    color: Theme.fgMuted
                    style: Theme.text.caption
                    text: qsTr("Loading Proton verification…")
                }
            }
        }
    }

    // Proton's page posts its token as a message. Keep the first one so a later reply cannot
    // replace it while the retry starts.
    readonly property string captureCode: "(function(){function remember(v){if(!v||!v.token||window.__hyperboxHv)return;window.__hyperboxHv={token:String(v.token),type:String(v.type||'captcha')};}function inspect(d){if(typeof d==='string'){try{d=JSON.parse(d)}catch(e){return}}if(!d||typeof d!=='object')return;if(d.type==='pm_captcha'&&d.token){remember({token:d.token,type:'captcha'})}else if(d.type==='HUMAN_VERIFICATION_SUCCESS'&&d.payload){remember({token:d.payload.token,type:d.payload.type||'captcha'})}}window.addEventListener('message',function(e){inspect(e.data)},false);})();"

    // The verification page may be a same-window postMessage; Qt WebEngine's own message does not
    // cross into QML, so read the page's variable briefly until it appears.
    Timer {
        interval: 200
        repeat: true
        running: root.visible && root.targetUrl !== "" && !root.finished
        onTriggered: root.checkToken()
    }

    WebEngineProfilePrototype {
        id: verifyProfilePrototype
        storageName: ""
        httpCacheType: WebEngineProfile.MemoryHttpCache
        persistentCookiesPolicy: WebEngineProfile.NoPersistentCookies
    }
}
