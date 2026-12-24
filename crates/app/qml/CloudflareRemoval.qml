import QtQuick
import QtQuick.Layouts
import Hyperbox
import Hyperbox.Ui

// The plan of a removal, under the things that go (CloudflareSteps, page `removal`): what stays on
// the domain and why, what happens to mail that comes later and to the account on each computer, a DMARC record that goes only when the
// person says so, and the address that the person types for a clear yes.
ColumnLayout {
    id: root

    required property CloudflareWords words
    // The `removalPlanned` answer of CloudflareSetup, or null.
    property var plan: null
    property alias typed: addressField.text
    property alias dmarcToo: dmarcSwitch.checked
    // The person typed the address of the mailbox.
    readonly property bool agreed: plan !== null && typed.trim().toLowerCase() === plan.address

    // For the tests, and the focus.
    readonly property alias addressField: addressField
    readonly property alias dmarcSwitch: dmarcSwitch
    readonly property alias staysList: staysList
    readonly property alias laterBanner: laterBanner
    readonly property alias unsentBanner: unsentBanner
    readonly property alias hereBanner: hereBanner

    // Another plan needs another yes.
    onPlanChanged: {
        typed = ""
        dmarcToo = false
    }

    spacing: 14

    HelpCard {
        visible: !!root.plan?.dmarc_choice
        Layout.fillWidth: true
        title: qsTr("The DMARC record")
        text: qsTr("It is the same as the one that a set-up adds, but nothing says that Hyperbox added it. If you use it for other mail of the domain, let it stay.")
        facts: root.plan?.dmarc_choice ? [{ label: root.plan.dmarc_choice.kind, value: root.plan.dmarc_choice.content }] : []
        Switch {
            id: dmarcSwitch
            text: qsTr("Delete it too")
        }
    }
    ColumnLayout {
        visible: staysList.steps.length > 0
        Layout.fillWidth: true
        spacing: 8
        Label {
            Layout.fillWidth: true
            style: Theme.text.labelSm
            color: Theme.fgMuted
            wrapMode: Text.WordWrap
            text: qsTr("Stays on the domain")
        }
        SetupSteps {
            id: staysList
            Layout.fillWidth: true
            steps: (root.plan?.stays ?? []).map(root.words.stays)
        }
    }
    Banner {
        id: laterBanner
        readonly property var says: root.plan ? root.words.laterMail(root.plan.later_mail) : null
        Layout.fillWidth: true
        tone: says?.tone ?? ""
        icon: says?.icon ?? "info"
        text: says?.text ?? ""
    }
    Banner {
        id: hereBanner
        readonly property bool here: root.plan?.here === true
        Layout.fillWidth: true
        tone: here ? "warning" : ""
        icon: here ? "alert" : "info"
        text: (here ? qsTr("The account and all its mail go from this computer too.") + " " : "")
            + qsTr("On other computers the account stops with a sign-in or a not found error.")
    }
    Banner {
        id: unsentBanner
        visible: (root.plan?.unsent ?? 0) > 0
        Layout.fillWidth: true
        tone: "warning"
        icon: "alert"
        text: root.plan?.unsent === 1 ? qsTr("1 unsent message in the Outbox is deleted too.")
            : qsTr("%1 unsent messages in the Outbox are deleted too.").arg(root.plan?.unsent ?? 0)
    }
    TextField {
        id: addressField
        Layout.fillWidth: true
        label: qsTr("Type the address to delete its mailbox")
        icon: "mail"
        hint: root.words.breakable(root.plan?.address ?? "")
    }
}
