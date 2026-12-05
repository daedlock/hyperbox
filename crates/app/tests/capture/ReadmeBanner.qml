import QtQuick
import QtQuick.Shapes
import Hyperbox.Ui

// The README banner, as the brand artboard "Hyperbox brand · hand-off" says (docs/brand/README.md):
// the wordmark in Space Grotesk 700 at -4.5 %, the icon 1.6 x the font size, the gap 0.45 x;
// the slogan in Space Grotesk, the rest in Geist. Drawn at 2x for HiDPI:
//   hb capture crates/app/tests/capture/ReadmeBanner.qml $PWD/docs/images/banner-dark.png 2560 880 dark
Rectangle {
    id: banner
    readonly property real u: width / 1280 // one banner pixel at 1x
    readonly property real word: 84 * u
    color: Theme.canvas

    FontLoader { id: grotesk; source: Qt.resolvedUrl("../../../../docs/brand/SpaceGrotesk-Bold.ttf") }

    // A low indigo light behind the lockup, as the brand's share card.
    Shape {
        anchors.fill: parent
        ShapePath {
            strokeWidth: -1
            strokeColor: "transparent"
            fillGradient: RadialGradient {
                centerX: banner.width / 2; centerY: banner.height * 0.32
                centerRadius: banner.width * 0.36
                focalX: centerX; focalY: centerY
                GradientStop { position: 0; color: Qt.alpha(Theme.accent, Theme.current === "light" ? 0.12 : 0.22) }
                GradientStop { position: 1; color: Qt.alpha(Theme.accent, 0) }
            }
            PathRectangle { width: banner.width; height: banner.height }
        }
    }

    Column {
        anchors.centerIn: parent
        spacing: 36 * banner.u
        Row {
            anchors.horizontalCenter: parent.horizontalCenter
            spacing: 0.45 * banner.word
            Image {
                anchors.verticalCenter: parent.verticalCenter
                source: Qt.resolvedUrl("../../../desktop/data/icons/hicolor/512x512/apps/email.hyperbox.Hyperbox.png")
                width: 1.6 * banner.word; height: width
                mipmap: true
            }
            Text {
                anchors.verticalCenter: parent.verticalCenter
                text: "hyperbox"
                color: Theme.fg
                font { family: grotesk.font.family; weight: 700; pixelSize: banner.word; letterSpacing: -0.045 * banner.word }
                renderType: Text.QtRendering
            }
        }
        Column {
            anchors.horizontalCenter: parent.horizontalCenter
            spacing: 14 * banner.u
            Text {
                anchors.horizontalCenter: parent.horizontalCenter
                text: "Hyper fast email client for the modern human, written in Rust."
                color: Theme.fg
                font { family: grotesk.font.family; weight: 700; pixelSize: 30 * banner.u; letterSpacing: -0.02 * 30 * banner.u }
                renderType: Text.QtRendering
            }
            Text {
                anchors.horizontalCenter: parent.horizontalCenter
                text: "Free and open source. For Linux and macOS."
                color: Theme.fgMuted
                font { family: Theme.fontSans; weight: 400; pixelSize: 22 * banner.u }
                renderType: Text.QtRendering
            }
        }
    }
}
