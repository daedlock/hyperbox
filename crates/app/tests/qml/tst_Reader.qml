import QtQuick
import QtQuick.Layouts
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. The reader on the demo mail (the Read*
// artboards): HTML mail in a web view with its remote images by default (owner decision
// 2026-11-11), and with the "block remote images" setting: "Show images" and "Always from …";
// plain text in QML, cached heights, the wheel over a mail, links, and
// attachments that open and save. It clicks the real controls (Banner buttons, the collapsed
// card, the file tile's menu, Save and Show in folder). The stack is used without AppShell,
// so opened files and links are recorded, not launched.
Item {
    id: test
    readonly property bool busy: driver.busy
    property var opened: []
    // mailto: links, for Hyperbox's own compose.
    property var composed: []
    property var notices: []
    property var clicked: ({})
    // The opened file was on this computer when the desktop got it.
    property bool openedHere: false
    property real digestHeight: 0
    // The body's height in each frame of the second visit to the newsletter, until its view is ready.
    // Only laid out: a tick before the layout (animations driven by a timer) shows a state never drawn.
    property var revisit: null
    FrameAnimation {
        running: test.revisit !== null
        onTriggered: if (test.laidOut() && test.body() && test.message()?.images_from === "linear.example.com")
            test.revisit.push(test.body().implicitHeight)
    }

    width: 1280
    height: 800

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    function openThread(subject) {
        for (let i = 0; i < inbox.threadCount; i++)
            if (inbox.data(inbox.index(i, 0), 0x0100 + 2) === subject) return reader.open(inbox.threadId(i))
        console.error("FAIL: no thread " + subject)
    }
    // The first item under `item` whose type name starts with `type` and that `match` accepts.
    function find(item, type, match) {
        if (!item) return null
        if (item.toString().startsWith(type) && (!match || match(item))) return item
        for (const child of item.children) {
            const found = find(child, type, match)
            if (found) return found
        }
        return null
    }
    function cards() { return stack.children.filter(c => c.toString().startsWith("MessageCard") && c.visible) }
    function body() { return find(stack, "HtmlBody") }
    function banner() { return find(stack, "Banner") }
    function message() { return stack.messages.length > 0 ? stack.messages[stack.messages.length - 1] : null }
    function file(index) { return cards()[cards().length - 1].attachments[index] }
    function chip() { return find(cards()[cards().length - 1], "AttachmentTile") }
    function button(item, type, text) { return find(item, type, b => b.text === text && b.visible) }
    // The window has run its layout: a new card has its width, so its cache key.
    function laidOut() { return !input.isPolishScheduled(test.Window.window) }
    function click(item) {
        check(item !== null, "a control to click")
        if (item) input.mouseClick(item)
    }

    ThreadListModel { id: inbox }
    ThreadReader { id: reader }

    ReaderPane {
        id: pane
        anchors.fill: parent
        MessageStack {
            id: stack
            Layout.fillWidth: true
            messages: reader.json.length > 0 ? JSON.parse(reader.json).messages : []
            // As AppShell: the newest message is open, and a click opens a collapsed one.
            openMessages: {
                const open = Object.assign({}, test.clicked)
                if (messages.length > 0) open[messages[messages.length - 1].id] = true
                return open
            }
            reader: reader
            flickable: pane.flickable
            onExpandClicked: id => test.clicked = Object.assign({}, test.clicked, { [id]: true })
            onOpenUrl: link => test.opened = test.opened.concat([link.toString()])
            onMailtoRequested: link => test.composed = test.composed.concat([link.toString()])
            onNotice: text => test.notices = test.notices.concat([text])
            onToast: options => test.notices = test.notices.concat([options.message])
            onLaunchRequested: file => {
                test.opened = test.opened.concat([file.toString()])
                test.openedHere = test.file(0).source !== ""
            }
            onFolderRequested: file => test.opened = test.opened.concat([stack.folderOf(file)])
        }
    }

    TestCase { id: input; when: false }

    readonly property string saveTo: "file:///tmp/hyperbox-reader-test-itinerary.pdf"

    // Each step waits until `until` holds (at most 8 s: the first web view starts Chromium), then runs `then`.
    StepDriver {
        id: driver
        timeout: 8000
        steps: [
            { what: "the demo syncs", until: () => inbox.threadCount === 16,
              then: () => {
                  // The settings of an earlier run.
                  stack.imagesFrom = []
                  stack.blockRemoteImages = false
                  test.openThread("Your receipt from Fly.io")
              } },
            { what: "by default HTML shows with its images", until: () => test.message()
                  && test.message().images_from === "stripe.example.com" && test.body() && test.body().ready,
              then: () => {
                  check(test.body().images, "remote images load by default")
                  check(test.banner() === null, "no banner by default")
                  check(test.body().html.indexOf("img-src data: http: https:;") > 0, "the view's policy allows images")
                  // The rest runs with the setting on.
                  stack.blockRemoteImages = true
                  test.openThread("Your weekly digest")
              } },
            { what: "the newsletter shows in a web view", until: () => test.message()
                  && test.message().images_from === "linear.example.com" && test.body() && test.body().ready,
              then: () => {
                  const m = test.message()
                  check(m.html && m.remote_content && m.body.length === 0, "an HTML message with remote content and no paragraphs")
                  check(!test.cards()[0].html, "the card shows the page in its padding, as text mail (HB-156)")
                  check(m.images_from === "linear.example.com", "images are allowed per domain, got " + m.images_from)
                  check(test.body().pageHeight > 400, "the body is as tall as the page, got " + test.body().pageHeight)
                  check(!test.body().images, "remote images are blocked")
                  check(test.body().profile.offTheRecord, "the web view's profile is off the record")
                  const doc = test.body().html
                  check(doc.indexOf("img-src data:;") > 0 && doc.indexOf("default-src 'none'") > 0, "the content policy blocks remote content")
                  check(test.banner() && test.banner().visible, "the banner says remote images are blocked")
                  check(test.banner().secondaryAction === "Always from linear.example.com", "Always from the domain")
                  test.digestHeight = test.body().pageHeight
              } },
            // The wheel over the mail scrolls the reader (Chromium keeps wheel events), once the
            // reader is laid out taller than the pane.
            { what: "the reader is taller than the pane", until: () => pane.flickable.contentHeight > pane.flickable.height + 100,
              then: () => {
                  const p = test.body().mapToItem(test, 100, 100)
                  input.mouseWheel(test, p.x, p.y, 0, -120)
              } },
            { what: "the wheel over the mail scrolls the reader", until: () => pane.flickable.contentY > 0,
              then: () => {
                  pane.flickable.contentY = 0
                  test.click(test.button(test.banner(), "Button", "Show images"))
              } },
            { what: "Show images loads them for this message only", until: () => !test.banner() && test.body().images && test.body().html.includes("img-src data: http: https:;"),
              then: () => {
                  check(stack.imagesFrom.length === 0, "Show images does not remember the sender")
                  // Away from the screen the view goes, and the height stays.
                  test.body().near = false
              } },
            { what: "a body away from the screen has no view", until: () => !test.body().ready,
              then: () => {
                  check(test.body().implicitHeight === test.digestHeight, "the body keeps its height without a view")
                  test.openThread("Your receipt from Fly.io")
              } },
            { what: "the receipt shows its banner", until: () => test.message() && test.message().images_from === "stripe.example.com"
                  && test.banner() !== null,
              then: () => {
                  check(test.file(0).name === "receipt-2318-4471.pdf" && !test.file(0).runsCode, "the receipt PDF can open")
                  test.click(test.button(test.banner(), "Button", "Always from stripe.example.com"))
              } },
            { what: "Always from remembers the domain", until: () => !test.banner() && test.body() && test.body().images,
              then: () => {
                  check(JSON.stringify(stack.imagesFrom) === '["stripe.example.com"]', "the allow list has the domain, got " + JSON.stringify(stack.imagesFrom))
                  test.revisit = []
                  test.openThread("Your weekly digest")
              } },
            { what: "the newsletter opens again at its cached height", until: () => test.message() && test.message().images_from === "linear.example.com" && test.body()
                  && test.laidOut(),
              then: () => {
                  check(test.body().knownHeight === test.digestHeight, "the cached height is used, got " + test.body().knownHeight)
                  check(test.body().implicitHeight === test.digestHeight, "the card never jumps while the view loads")
                  check(test.banner() !== null, "Show images was for that visit only")
              } },
            { what: "the newsletter loads again", until: () => test.body().ready,
              then: () => {
                  check(test.revisit.length > 0 && test.revisit.every(h => h === test.digestHeight),
                        "the card never jumps in any frame while the view loads, got " + test.revisit.join(" "))
                  test.revisit = null
                  // Web links go to the desktop's browser, mail links to Hyperbox's compose; other
                  // schemes go nowhere.
                  stack.link("https://linear.example.com/hyperbox/digest")
                  stack.link("mailto:billing@fly.example.com")
                  stack.link("file:///etc/passwd")
                  stack.link("javascript:alert(1)")
                  check(JSON.stringify(test.opened) === '["https://linear.example.com/hyperbox/digest"]',
                        "only web links open in the browser, got " + JSON.stringify(test.opened))
                  check(JSON.stringify(test.composed) === '["mailto:billing@fly.example.com"]',
                        "a mail link opens Hyperbox's compose, got " + JSON.stringify(test.composed))
                  test.opened = []
                  test.openThread("Photos from the weekend")
              } },
            { what: "a personal HTML note has no banner", until: () => test.message() && test.message().from === "Dalia Aziz" && test.body(),
              then: () => {
                  check(test.message().html && !test.message().remote_content, "HTML without remote content")
                  check(test.banner() === null, "no banner without remote content")
                  test.openThread("Flight change for Friday")
              } },
            // Laid out (the cards have their places) before the click.
            { what: "plain text is a page too (docs/adr/0015)", until: () => stack.messages.length === 3 && test.cards().length === 3
                  && test.cards()[2].y > test.cards()[1].y && test.cards()[1].y > test.cards()[0].y,
              then: () => {
                  check(stack.messages[2].html && stack.messages[2].plain, "plain text shows in a web view")
                  check(!test.cards()[2].html, "a plain card keeps its padding")
                  check(test.cards()[0].collapsed && test.cards()[1].collapsed && !test.cards()[2].collapsed, "the newest message is open")
                  check(test.cards()[2].bodyComponent !== null, "the newest shows its page")
                  test.click(test.cards()[0])
              } },
            { what: "a click opens an older message", until: () => !test.cards()[0].collapsed,
              then: () => { pane.flickable.contentY = Math.max(0, pane.flickable.contentHeight - pane.flickable.height) } },
            { what: "the file is in view", until: () => test.chip().mapToItem(test, 0, 0).y + test.chip().height <= test.height,
              then: () => input.mouseClick(test.chip(), 80, 50, Qt.RightButton) },
            { what: "a right click on a file opens its menu", until: () => stack.fileMenu.opened,
              then: () => test.click(test.find(stack.fileMenu.contentItem, "MenuItem", i => i.text === "Open in app" && i.visible)) },
            { what: "Open fetches the file to a private folder for the desktop", until: () => test.opened.length === 1,
              then: () => {
                  check(/^file:\/\/\/.*\/(opened|hyperbox-demo-\d+\.attachments)\/\d+-2\/itinerary-updated\.pdf$/.test(test.opened[0]), "a local file URL, got " + test.opened[0])
                  check(test.file(0).phase === "rest", "the file is back at rest")
                  check(test.openedHere, "a file opened in an app is here at once, so it is never offline")
                  stack.offline = true
              } },
            { what: "offline, files wait for the network", until: () => test.chip().offline || test.file(0).source !== "",
              then: () => {
                  // Open in app left a private copy: this file is here, so it works offline.
                  check(test.file(0).source !== "" && !test.chip().offline, "a file on this computer is not offline")
                  check(test.chip().saveButton.enabled, "Save works offline for a file that is here")
                  stack.offline = false
                  input.mouseMove(test.chip(), 80, 50)
                  test.click(test.chip().saveButton)
              } },
            { what: "Download asks where to save", until: () => stack.saveDialog.visible,
              then: () => {
                  check(/\/itinerary-updated\.pdf$/.test(stack.saveDialog.selectedFile.toString()), "the dialog offers the file's name")
                  // The test never writes to the real Downloads folder: it closes the dialog and saves
                  // to its own file, as the dialog's Accept does.
                  stack.saveDialog.reject()
                  stack.save(test.message().id, "2", "itinerary-updated.pdf", test.saveTo)
              } },
            { what: "Save writes the file where the user chose", until: () => test.file(0).phase === "saved",
              then: () => {
                  check(test.notices[test.notices.length - 1] === "Saved itinerary-updated.pdf", "the toast says it, got " + test.notices)
                  test.click(test.find(test.chip(), "TextLink", t => t.text === "Show in folder"))
              } },
            { what: "Show in folder opens the folder", until: () => test.opened.length === 2,
              then: () => {
                  check(test.opened[1] === "file:///tmp", "the folder, got " + test.opened[1])
                  stack.save(test.message().id, "2", "itinerary-updated.pdf", "file:///hyperbox-no-such-folder/x.pdf")
              } },
            { what: "a failed save says so", until: () => test.notices[test.notices.length - 1] === "Could not save itinerary-updated.pdf.",
              then: () => {
                  check(test.file(0).phase === "rest", "the file is fine: only the save failed")
                  // Leave the settings as a new install has them.
                  stack.imagesFrom = []
                  stack.blockRemoteImages = false
              } },
        ]
    }
}
