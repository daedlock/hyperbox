import QtQuick
import QtQuick.Layouts
import Hyperbox.Ui

// Over the rows of a mail list: why its mail cannot sync, when Hyperbox tries again, and the one
// step that helps (artboard Offline). The mailbox list and each column of the Board have one.
Banner {
    id: banner

    // The sync state of the list under the banner.
    required property MailStatus status
    // Why the list's folder did not load; empty when it did.
    property string folderError: ""
    // -1 when no account is the cause.
    signal retryRequested(real account)
    signal settingsRequested(real account)

    readonly property var problem: status.problem
    // A server wait is not a failure (triage.md H8): the footer and the reader say it.
    // "Do not trust" on Bridge's new certificate removes it (FixBridgeCert declinedMail);
    // the footer and the rail badge stay.
    readonly property bool needed: problem ? problem.state !== "busy" && !problem.declined : folderError !== ""

    shown: needed
    // A problem that the account page fixes says so: danger, and "Fix".
    tone: problem?.fix ? "danger" : "warning"
    primary: !!problem?.fix
    text: problem === null ? folderError : (problem.reason + " " + status.nextTry(problem, clock.now)).trim()
    action: problem?.fix === "bridgeCert" ? qsTr("Review") : problem?.fix ? qsTr("Fix")
        : problem?.state === "signIn" ? qsTr("Open Settings") : qsTr("Retry")
    onActionClicked: {
        if (problem?.fix || problem?.state === "signIn") settingsRequested(problem.id)
        else retryRequested(problem ? problem.id : -1)
    }

    Layout.fillWidth: true
    Layout.leftMargin: 12
    Layout.rightMargin: 12
    Layout.bottomMargin: 10

    Timer {
        id: clock
        property real now: Date.now()
        running: banner.visible && (banner.problem?.retryAt ?? 0) > 0
        interval: 1000
        repeat: true
        triggeredOnStart: true
        onTriggered: now = Date.now()
    }
}
