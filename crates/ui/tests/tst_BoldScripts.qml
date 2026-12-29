import QtQuick
import QtTest
import Hyperbox.Ui
import "support"

// Run by crates/app/tests/qml.rs. Geist has no Chinese, Japanese, Korean, Arabic, Hebrew or Thai, so a
// font of the system draws them. On macOS a bolder word in these scripts has more ink than the same word
// in the regular weight, in a label and in the composer's editor.
Item {
    id: test
    width: 640
    height: 340
    readonly property bool busy: driver.busy
    readonly property var words: ["Hello", "中文测试", "日本語", "한국어", "النص", "טקסט", "ตัวหนา"]
    property var picture

    function check(ok, what) { if (!ok) console.error("FAIL: " + what) }
    function ink(cell) {
        const at = cell.mapToItem(test, 0, 0)
        let sum = 0
        for (let y = at.y; y < at.y + cell.height; y++)
            for (let x = at.x; x < at.x + cell.width; x++) sum += 255 - picture.red(x, y)
        return sum
    }
    // The first picture can come before the first frame.
    function drawn() {
        picture = result.grabImage(test)
        return picture.red(1, 1) === 255 && ink(rows.itemAt(0).children[0]) > 0
    }

    TestResult { id: result }

    component Cell: Item { width: 128; height: 44 }
    component Label: Cell {
        property alias weight: label.font.weight
        property alias text: label.text
        Text { id: label; anchors.centerIn: parent; color: "black"; font.family: Theme.fontSans; font.pixelSize: 26 }
    }
    component Editor: Cell {
        property string html
        RichTextArea {
            anchors.fill: parent
            color: "black"
            font.pixelSize: 26
            Component.onCompleted: load(parent.html, "")
        }
    }

    Rectangle { anchors.fill: parent; color: "white" }
    Column {
        Repeater {
            id: rows
            model: test.words
            Row {
                required property string modelData
                Label { text: modelData }
                Label { text: modelData; weight: Font.Medium }
                Label { text: modelData; weight: Font.DemiBold }
                Editor { html: `<p>${modelData}</p>` }
                Editor { html: `<p><b>${modelData}</b></p>` }
            }
        }
    }

    StepDriver {
        id: driver
        steps: Qt.platform.os !== "osx" ? [] : [
            { what: "the words show", until: test.drawn, then: () => test.words.forEach((word, i) => {
                  const [plain, medium, bold, written, writtenBold] = rows.itemAt(i).children.map(test.ink)
                  const compare = (heavy, light, least, what) =>
                      test.check(heavy > light * least, `${what} "${word}" has ${(heavy / light).toFixed(2)} times the ink of regular`)
                  compare(medium, plain, 1.02, "medium")
                  compare(bold, plain, 1.08, "semibold")
                  compare(writtenBold, written, 1.08, "in the editor, bold")
              }) },
        ]
    }
}
