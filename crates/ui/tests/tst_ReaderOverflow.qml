import QtQuick
import Hyperbox.Ui
import "support"

// Parts of the reader that hold names stay inside it in a narrow column: the thread header's
// folders go on to a next line, and a draft line's long recipient gives way, so its trash button
// stays in the line.
Item {
    id: test
    readonly property bool busy: driver.busy
    width: 600
    height: 400

    Column {
        width: 320
        spacing: 12
        ThreadHeader {
            id: header
            width: parent.width
            subject: "Quarterly planning"
            account: "Work"
            address: "someone.with.a.long.address@example.com"
            folders: ["Inbox", "Clients", "North region", "Invoices 2026"]
        }
        ReplyDraftLine {
            id: line
            width: parent.width
            to: ["Alexandria Konstantinopoulou-Whitfield", "Bartholomew Featherstonehaugh"]
            text: "Thanks, I will read it today."
        }
    }

    function check(ok, message) { if (!ok) console.error("FAIL: " + message) }
    function all(item, match, acc) {
        acc = acc || []
        if (match(item)) acc.push(item)
        for (const child of item.children) all(child, match, acc)
        return acc
    }

    StepDriver {
        id: driver
        steps: [
            { what: "laid out", then: () => {
                  const badges = test.all(header, i => i instanceof Badge && i.visible)
                  test.check(badges.length === 4, "every folder shows, got " + badges.length)
                  for (const b of badges) {
                      const right = b.mapToItem(header, b.width, 0).x
                      test.check(right <= header.width + 0.5, `${b.text} ends inside the header: ${right} > ${header.width}`)
                  }
                  test.check(badges.some(b => b.y > 0), "the folders that do not fit go on to a next line, under the account")
                  const trash = test.all(line, i => i instanceof IconButton && i.visible)[0]
                  const end = trash.mapToItem(line, trash.width, 0).x
                  test.check(end <= line.width - line.rightPadding + 0.5, `the trash button stays in the line: ${end} > ${line.width}`)
              } },
        ]
    }
}
