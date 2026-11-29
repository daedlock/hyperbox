import QtQuick
import Hyperbox

// One call to the booking service through `Booking.call` (booking.rs), with its answer:
//     BookingCall { id: check; onDone: answer => …; onFailed: (text, field, code) => … }
//     check.run("slugCheck", { slug: "hossam" })
// A new run replaces the one that waits: only the last answer arrives.
QtObject {
    id: call
    property string pending: ""
    readonly property bool busy: pending !== ""
    signal done(var answer)
    signal failed(string text, string field, string code)
    function run(op, args) { pending = Booking.call(op, JSON.stringify(args ?? {})) }
    function cancel() { pending = "" }
    property Connections answers: Connections {
        target: Booking
        function onAnswered(request, error, field, code, json) {
            if (request !== call.pending) return
            call.pending = ""
            if (error !== "") call.failed(error, field, code)
            else call.done(json === "" ? null : JSON.parse(json))
        }
    }
}
