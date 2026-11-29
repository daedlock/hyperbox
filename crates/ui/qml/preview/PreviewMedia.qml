import QtQuick
import QtQuick.Layouts
import QtMultimedia
import Hyperbox.Ui

// Audio or video in the previewer (attachments.md P4, P5), with Qt Multimedia. Nothing plays until
// the person asks (no autoplay). Audio: a calm card with the type icon, the name and the length
// (.hb-qv__audio). Video: the picture fit to the space. The previewer's footer holds the player:
// toggle(), seek(ms), `playing`, `position`, `duration`, `muted`. `noPlayer` when this computer
// cannot play the file (S11).
//     PreviewMedia { source: localCopy; video: false; name: "voice-note.ogg" }
FocusScope {
    id: root

    property url source
    property bool video: false
    property string name
    readonly property bool playing: player.playbackState === MediaPlayer.PlayingState
    readonly property real position: player.position
    readonly property real duration: player.duration
    readonly property alias muted: output.muted
    readonly property bool noPlayer: player.error !== MediaPlayer.NoError || player.mediaStatus === MediaPlayer.InvalidMedia
    readonly property bool isMedia: true

    // The previewer's viewer interface.
    readonly property bool failed: false
    readonly property bool needsPassword: false
    readonly property bool wrongPassword: false
    readonly property bool tooLarge: false
    readonly property string selectedText: ""

    function toggle() {
        if (playing) player.pause()
        else player.play()
    }
    function seek(ms) { player.position = Math.max(0, Math.min(player.duration, ms)) }
    function toggleMute() { output.muted = !output.muted }
    // "0:42", "1:03:10".
    function clock(ms) {
        const s = Math.floor(ms / 1000)
        const h = Math.floor(s / 3600)
        const m = Math.floor(s % 3600 / 60)
        const sec = String(s % 60).padStart(2, "0")
        return h > 0 ? `${h}:${String(m).padStart(2, "0")}:${sec}` : `${m}:${sec}`
    }

    MediaPlayer {
        id: player
        source: root.source
        audioOutput: AudioOutput { id: output }
        videoOutput: root.video ? picture : null
    }

    VideoOutput {
        id: picture
        visible: root.video
        anchors { fill: parent; margins: 24 }
        fillMode: VideoOutput.PreserveAspectFit
    }

    // .hb-qv__audio: 360px, padding 32px 24px 28px, canvas, shadow-card, radius-lg.
    Surface {
        visible: !root.video
        anchors.centerIn: parent
        width: 360
        height: audioColumn.implicitHeight + 60
        level: Theme.shadow.card
        radius: Theme.radiusLg
        color: Theme.canvas
        ColumnLayout {
            id: audioColumn
            anchors { top: parent.top; topMargin: 32; horizontalCenter: parent.horizontalCenter }
            width: parent.width - 48
            spacing: 8
            // .hb-qv__audioicon: 64px, surface-selected, radius-lg.
            Rectangle {
                Layout.alignment: Qt.AlignHCenter
                Layout.bottomMargin: 4
                implicitWidth: 64
                implicitHeight: 64
                radius: Theme.radiusLg
                color: Theme.surfaceSelected
                Icon { anchors.centerIn: parent; name: "volume"; size: 28; color: Theme.fgMuted }
            }
            Label {
                Layout.fillWidth: true
                horizontalAlignment: Text.AlignHCenter
                style: Theme.text.label
                elide: Text.ElideMiddle
                text: root.name
            }
            Label {
                Layout.fillWidth: true
                horizontalAlignment: Text.AlignHCenter
                style: Theme.text.caption
                color: Theme.fgSubtle
                font.features: { "tnum": 1 }
                text: root.duration > 0 ? root.clock(root.duration) : " "
            }
        }
    }
}
