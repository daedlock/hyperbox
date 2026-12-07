import QtQuick
import Hyperbox
import Hyperbox.Ui
import Hyperbox.Render

// A stored signature drawn as mail shows it (docs/adr/0025), on the light or the dark paper: the
// account page's card and the composer's block. Only the logo comes from the network, from
// Hyperbox's image host; the link icons are in the page. Its height follows the page.
//     SignaturePreview { stored: JSON.stringify(signature.stored); dark: Theme.surface.hslLightness < 0.5 }
Item {
    id: root

    // The stored signature as JSON (either form); "" for none.
    property string stored
    property bool dark: false
    // For tests: the page on show.
    readonly property alias document: doc
    readonly property bool ready: doc.html !== "" && doc.loaded === doc.html

    implicitWidth: 320
    implicitHeight: Math.max(1, doc.pageHeight)

    SignatureView {
        id: view
        stored: root.stored
        dark: root.dark
        onImageReady: (url, bytes) => doc.supplyImage(url, bytes)
    }

    MailDocument {
        id: doc
        width: root.width
        height: implicitHeight
        enabled: false
        html: view.html
        images: true
        defaultFont: Theme.text.body.font
        Component.onCompleted: listenForImages(true)
        onImageRequested: url => view.fetchImage(url)
        Accessible.ignored: true
    }
}
