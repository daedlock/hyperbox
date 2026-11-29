import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Capture driver for the account error cards (HB-223, HB-226; artboards FixOutlookImap,
// FixFastmailPlan, FixAdminConsent) in the whole app window. The demo stage picks the board, the
// out file's folder and name the stills (<name>-<state>.png next to it):
//   HYPERBOX_DEMO_STATE=fix-fastmail hyperbox-capture file://$PWD/crates/app/tests/capture/AccountFix.qml /tmp/fix/FixFastmailPlan-dark-0.png 1280 800 dark
// The last part of the name is the group: run 0, 1, 2 … until a run saves nothing. Each run
// saves three stills (hyperbox-capture waits 15 s at most); the steps before them run without
// grabs.
// fix-outlook, fix-fastmail, fix-consent. States as the boards name them: banner, bannerFocus,
// focus, page, hover, pressed, accounts; then per board: waiting and failed (Outlook: the browser
// steps are MailService's signals, no browser opens); password, checking, failed, done (Fastmail);
// copyHover, copied, checking, failed, done (Microsoft 365). Hover and pressed are drawn with the
// buttons' forceState.
Item {
    id: test
    property bool busy: driver.busy && stills < (group + 1) * 3
    width: 1280
    height: 800

    readonly property string out: Qt.application.arguments.filter(a => !a.startsWith("-qmljsdebugger="))[2]
    readonly property string theme: Qt.application.arguments.filter(a => !a.startsWith("-qmljsdebugger="))[5] ?? "dark"
    readonly property string name: out.replace(/^.*\//, "").replace(/-\d+\.png$/, "")
    readonly property int group: Number(out.replace(/^.*-(\d+)\.png$/, "$1"))
    property int stills: 0
    readonly property string folder: out.replace(/[^/]*$/, "")
    property int pending: 0

    function findBy(item, match) {
        for (const c of item.children) {
            if (c.visible && match(c)) return c
            const found = findBy(c, match)
            if (found) return found
        }
        return null
    }
    function click(item) {
        if (item) events.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }
    function type(text) {
        for (const c of text) events.keyClickChar(c, Qt.NoModifier, -1)
    }
    function save(state) {
        pending++
        main.contentItem.grabToImage(result => {
            result.saveToFile(folder + name + "-" + state + ".png")
            pending--
        })
    }
    function unfocus() { main.contentItem.forceActiveFocus() }
    function signIn(state, json) {
        MailService.microsoftSignIn(problem().id, state, JSON.stringify(json))
    }
    function problem() {
        return JSON.parse(MailService.accountStatesJson).find(a => a.fix !== "") ?? null
    }
    TestEvent { id: events }

    Main { id: main }

    readonly property var shell: main.contentItem.children[0].children.find(c => c.item && c.item.compose)?.item ?? null
    readonly property var settings: main.contentItem.children[0].children.find(c => c.item && c.item.removeDialog)?.item ?? null
    readonly property var pages: settings ? settings.pages : null
    readonly property var page: pages ? pages.accountPage : null
    readonly property var card: page ? page.fixCard : null
    readonly property var banner: shell ? findBy(shell, c => c.actionClicked !== undefined && c.secondaryAction !== undefined) : null
    property string fix: ""

    // Each still: set up, wait for the layout, grab, wait for the file.
    function still(state, setUp, until) {
        return [
            { what: state, then: setUp ?? (() => {}) },
            { what: state + ": ready", until: until },
            { what: state + ": grab", then: () => {
                Theme.current = test.theme
                if (Math.floor(test.stills++ / 3) === test.group) test.save(state)
            } },
            { what: state + ": saved", until: () => test.pending === 0 },
        ]
    }
    readonly property var common: [
        { what: "the card's problem shows", until: () => test.shell !== null && test.problem() !== null && test.banner?.visible,
          then: () => { test.fix = test.problem().fix; Theme.current = test.theme } },
        ...still("banner", () => test.unfocus()),
        ...still("bannerFocus", () => test.banner.focusAction()),
        // The tests click the real button; a still needs only the page.
        ...still("focus", () => test.banner.actionClicked(),
                 () => test.page?.visible && test.card?.visible && test.card.actionButton(0)?.activeFocus),
        ...still("page", () => {
            test.unfocus()
            test.pages.openUrl = url => {}
            test.pages.reconnectAccount = id => {}
            test.pages.cancelSignIn = () => test.signIn("cancelled", {})
        }),
        ...still("hover", () => (test.fix === "adminConsent" ? test.page.approvalLink.button : test.card.headButton ?? test.card.actionButton(0)).forceState = "hover"),
        ...still("pressed", () => {
            if (test.fix === "adminConsent") test.page.approvalLink.button.forceState = ""
            else test.card.headButton.forceState = ""
            test.card.actionButton(0).forceState = "active"
        }),
        { what: "pressed ends", then: () => test.card.actionButton(0).forceState = "" },
    ]
    readonly property var outlook: [
        ...still("waiting", () => {
            test.click(test.card.actionButton(0))
            test.signIn("browser", { text: "", url: "https://login.example.com/" })
            test.signIn("waiting", { text: "" })
            test.unfocus()
        }, () => test.card.waiting),
        { what: "cancel", then: () => test.click(test.card.actionButton(1)) },
        ...still("failed", () => {
            test.click(test.card.actionButton(0))
            test.signIn("refused", {})
        }, () => !test.card.waiting),
    ]
    readonly property var fastmail: [
        ...still("password", () => test.click(test.card.actionButton(0)), () => test.page.passwordField.visible),
        ...still("checking", () => {
            test.page.passwordField.text = "abcd-efgh-ijkl-mnop"
            test.page.fixStep = "checking"
        }),
        ...still("failed", () => {
            test.page.fixStep = "password"
            test.click(test.card.actionButton(0))
        }, () => test.page.fixStep === "refused"),
        ...still("done", () => test.click(test.card.actionButton(0)), () => test.problem() === null && test.pages.toast.visible),
    ]
    readonly property var consent: [
        ...still("copied", () => test.click(test.page.approvalLink.button), () => test.page.approvalLink.showCopied),
        ...still("checking", () => { test.unfocus(); test.page.fixStep = "checking" }),
        ...still("failed", () => {
            test.page.fixStep = ""
            test.click(test.card.actionButton(0))
        }, () => test.page.fixStep === "refused"),
        ...still("done", () => test.click(test.card.actionButton(0)), () => test.problem() === null && test.pages.toast.visible),
    ]
    readonly property var accounts: [
        ...still("accounts", () => {
            test.unfocus()
            test.page.back()
        }, () => test.pages.accountList.visible),
        // The row's Fix opens the page again.
        { what: "reopen", then: () => test.click(test.findBy(test.pages.accountList, c => c.text === "Fix" && c.clicked !== undefined)) },
        { what: "reopened", until: () => test.page.visible && test.card.visible, then: () => test.unfocus() },
    ]

    StepDriver {
        id: driver
        windows: [main]
        timeout: 10000
        steps: [...test.common, { what: "board", then: () => {
            const rest = test.fix === "outlookImap" ? [...test.accounts, ...test.outlook]
                : test.fix === "fastmailPlan" ? [...test.accounts, ...test.fastmail] : [...test.accounts, ...test.consent]
            driver.steps = [...driver.steps, ...rest]
        } }]
    }
}
