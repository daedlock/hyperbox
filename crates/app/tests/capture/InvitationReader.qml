import QtQuick
import QtQuick.Layouts
import Hyperbox
import Hyperbox.Ui

// Invitation capture: InvitationView in a message card, from engine-shaped data (InvitationModel's
// JSON) and the demo calendar's day (Wed 11 Nov 2026: "1:1 with Omar", "Dentist"), at the reader
// width of a window: 1280 (card 504), 1890 (784) or 500 (compact, 416).
// hyperbox-capture file://…/InvitationReader.qml out.png 1280 2600 dark
Rectangle {
    id: root
    color: Theme.canvas
    property bool busy: true
    Timer { interval: 2500; running: true; onTriggered: root.busy = false }
    readonly property int cardWidth: width >= 1800 ? 784 : width >= 1200 ? 504 : width - 84

    function at(h, m) { return new Date(2026, 10, 11, h, m).getTime() }
    readonly property var lina: ({ name: "Lina Haddad", email: "lina@example.com" })
    function event(extra) {
        return Object.assign({ kind: "event", account: 1, id: 7, method: "request", outcome: "taken", verified: true,
            title: "Design review: calendar sync", startMs: at(11, 15), endMs: at(12, 15), allDay: false, startDate: "", endDate: "",
            location: "Room 4", joinUrl: "https://meet.google.com/abc-defg-hij", joinName: "Google Meet", rrule: [],
            organizer: lina, others: 3, sentBy: "", organizerChanged: false, updated: false, answer: "", delivery: "",
            reason: "", answers: [], tally: { yes: 0, maybe: 0, no: 0, none: 0 } }, extra)
    }
    readonly property var states: [
        ["request, conflict", event({})],
        ["sent", event({ startMs: at(14, 0), endMs: at(15, 0), answer: "yes", delivery: "sent" })],
        ["sending", event({ startMs: at(14, 0), endMs: at(15, 0), answer: "yes", delivery: "queued" })],
        ["failed", event({ startMs: at(14, 0), endMs: at(15, 0), answer: "yes", delivery: "failed", reason: "Fastmail refused the answer." })],
        ["update", event({ startMs: at(14, 0), endMs: at(15, 0), location: "Room 6", updated: true })],
        ["delegate", event({ startMs: at(14, 0), endMs: at(15, 0), sentBy: "Sara Nabil" })],
        ["cancel", event({ method: "cancel", outcome: "cancelled", id: -1, startMs: at(14, 0), endMs: at(15, 0), joinName: "", joinUrl: "" })],
        ["reply", event({ method: "reply", outcome: "answer", id: -1, startMs: at(14, 0), endMs: at(15, 0), joinName: "", joinUrl: "",
            answers: [{ name: "Omar Farouk", email: "omar@example.org", answer: "yes" }], tally: { yes: 3, maybe: 1, no: 0, none: 1 } })],
        ["notvouched", { kind: "notVouched" }],
    ]

    Column {
        x: 24
        y: 24
        spacing: 24
        Repeater {
            model: root.states
            delegate: Surface {
                required property var modelData
                width: root.cardWidth + 36
                height: view.implicitHeight + 36
                level: Theme.shadow.card
                radius: Theme.radiusLg
                color: Theme.surfaceCard
                InvitationView {
                    id: view
                    x: 18
                    y: 18
                    width: root.cardWidth
                    accountId: 1
                    model: QtObject {
                        readonly property string json: JSON.stringify(modelData[1])
                        signal answerFailed(string text, bool retry)
                        function load(message, account) {}
                        function answer(value) {}
                    }
                }
            }
        }
    }
}
