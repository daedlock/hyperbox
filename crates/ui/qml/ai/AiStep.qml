import QtQuick

// What an AI run does now, in words: the step ids of the app's `ai_run` (from
// `hyperbox_ai::steps`) and the feature's own ids in `words`.
//     AiStep { id: step; step: editor.aiStep; backendName: editor.backendName
//              words: ({ layout: qsTr("Laying out the signature") }) }
//     Label { text: step.text }
QtObject {
    id: root

    property string step: ""
    // The AI backend's name ("Claude Code").
    property string backendName: ""
    // The feature's own steps: { id: words }.
    property var words: ({})

    readonly property string text: {
        const backend = backendName || qsTr("AI")
        if (words && words[step] !== undefined) return words[step]
        switch (step) {
        case "thinking": return qsTr("%1 is thinking").arg(backend)
        case "web": return qsTr("Searching the web")
        case "download": return qsTr("Downloading a file")
        case "image": return qsTr("Editing an image")
        case "working": return qsTr("%1 is working").arg(backend)
        case "retrying": return qsTr("The provider is busy. Trying again")
        }
        return ""
    }
}
