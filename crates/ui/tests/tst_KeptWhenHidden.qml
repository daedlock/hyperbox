import QtQuick
import Hyperbox.Ui

// Run by crates/app/tests/qml.rs. An icon makes its shape only once it shows, and keeps it when
// its page hides and shows again: a compact page change hid and showed every icon of the thread
// list, and building them again cost 100–450 ms.
Item {
    width: 200
    height: 100

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    // The icon's drawing: the Loader's item.
    function shape(icon) {
        for (const c of icon.children) if (c.item !== undefined) return c.item
        return null
    }

    Item {
        id: page
        visible: false
        Icon { id: icon; name: "archive" }
    }

    Component.onCompleted: {
        check(shape(icon) === null, "a hidden icon makes no shape")
        page.visible = true
        const made = shape(icon)
        check(made !== null, "the icon makes its shape when it shows")
        page.visible = false
        page.visible = true
        check(shape(icon) === made, "the shape is kept when the page hides and shows again")
    }
}
