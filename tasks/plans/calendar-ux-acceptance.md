# Calendar interaction review

The review compares the native calendar with CalendarEventDetails, CalendarEventCreate and CalendarEventEditor. The reference files are in [the calendar artboard inventory](../../design/references/calendar/README.md). Implementation evidence from the fake Google server is separate from evidence from the running interface.

## First observations

- The rendered details card gives the event title priority and puts Join beside the location. The account and calendar are visible. Three attendees fit at 1280 × 800 with the list expanded. A check mark reads as accepted. The amber information icon for a tentative response needs a clearer shape or a visible “Maybe” label. A short tooltip alone requires a person to inspect guests one at a time.
- The event creation artboard puts guests and the video action directly in quick entry. The first native draft required saving the event, reopening it, choosing Edit and saving again to invite someone. The team is adding these actions to initial creation.
- A user who closes Google's consent tab must be able to cancel sign-in in Hushbox and continue editing the draft. The first native form disabled Close and Escape throughout the full ten-minute browser timeout. The team is separating browser consent from the in-flight save.

## Native verification

- The isolated details capture used the native Qt runtime, a fake event and synthetic guest addresses. It showed the initial avatars and status icons. The team changed the tentative mark to a question mark after review.
- The revised organizer editor opens against the right edge. A native fixture opened a one-day event on Thursday, November 12 and found Thursday in both date fields. Save preserved the original event boundaries.
- A separate native fixture removed an attendee, entered a new guest email, selected Add Google Meet and clicked Save. The fake service received the organizer, the added guest and the Meet request. Cancel sign-in kept the edited guest list on screen and made it editable again.
- The integrated native capture binary opened Product sync in Week by mouse. The popup stayed inside the window in dark 1280 × 800 and light 800 × 620. I inspected the organizer star, accepted check, tentative question mark, initial avatars, guest expander, Join action and personal response. At the narrower size, the card moved to the other side of its anchor. [Dark details capture](../../design/references/calendar/native-interactions/details-dark-1280x800.png)
- From Weekly planning, I clicked Edit, entered a synthetic guest address and checked Add Google Meet. The right-side light editor remained above the visible week and the footer read “Save & send updates”. [Light editor capture](../../design/references/calendar/native-interactions/editor-light-1280x800.png)
- The integrated product walkthrough created a timed event from a grid drag, reopened its details, edited its guests and requested Meet. The demo store retained the changes on reload. The Zoom fixture showed a provider-named Join action and hid its raw invitation until requested. The review used the demo and fake providers. External browser handoff, real photos and delivery of guest emails were outside the fixtures.
- The Month overflow walkthrough showed all-day events before timed events. Escape returned focus to the overflow control and keyboard selection opened details. The first integrated build still showed October in the mini calendar beside the November month grid. Its combined quick-create test also reported a Day highlight mismatch. Both findings were returned to the implementer for a native recheck.

## Verdict on the five revised interactions

I approve the five workflows for a test-account trial. My independent native UX grade is **9.62/10** for the final native build. This is one reviewer's judgement, with equal weight for each workflow. It applies to the native interface with synthetic data.

| Workflow | Grade | Basis |
| --- | ---: | --- |
| Attendance | 9.5 | Guests stay easy to scan in the expanded card. The star, check and question mark have distinct shapes. The collapsed list takes one click to inspect. Photo downloads and the appearance of actual contact photos were outside this fixture. |
| Join | 9.7 | The provider-named action gives immediate access to the meeting. A failed launch leaves Copy link available. The fixture supplied a failing opener, confirmed that the complete Zoom URL including the passcode reached it, and clicked Copy link. |
| Day, Week and Month | 9.6 | The main view and mini calendar agree on their date and range. The scoped busy marks, keyboard view changes, overflow selection and focus restoration passed. |
| Grid creation | 9.6 | Click and drag both produce a draft. The selected time and calendar carry into the form. Guest invitations and Meet are available on the first save. Cancelling sign-in retains the draft. |
| Organizer editing | 9.7 | Two compact date buttons use the grid’s clock format. The chooser supports past dates, inclusive all-day ranges and keyboard time entry. Escape returned to the editor and preserved its draft. The invitees, Meet control and Save action stayed visible together at 1280 × 800. |

The previous review scored the five flows at 9.50 because the editor required typing ISO dates and 24-hour times. The developer replaced both pairs of fields with date and time choosers. In a separate native Qt walkthrough I opened a one-day event from 2024, changed its date by keyboard and pressed Escape. The editor retained the previous value. I then clicked November 14 and Apply. Save emitted November 15 as the exclusive end. For a timed event I typed “1:30 pm” in the chooser, saw “1:30 PM” in the editor, and confirmed the saved interval retained the original end. [Revised editor capture](../../design/references/calendar/native-interactions/editor-light-1280x800.png)

The final embedded binary completed both [`tst_CalendarQuickCreate`](../../crates/app/tests/qml/tst_CalendarQuickCreate.qml) and [`tst_CalendarProductJourney`](../../crates/app/tests/qml/tst_CalendarProductJourney.qml) on an isolated Qt display. This rerun covered the corrected Day and Month highlights, summary counts across the full visible month and the Join fallback. It also confirmed that the calendar opens after fixing a layout loop associated with a hidden Meet-failure banner. The captures show static states with reduced motion. They do not measure startup, animation frame times or Google delivery.
