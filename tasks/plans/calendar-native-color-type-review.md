# Native calendar typography, color and keyboard review

The shipped Day, Week and Month views, event details, quick creation and organizer editor passed this review. **Color scored 9.7/10 and typography scored 9.6/10.** The previous System-theme rendering used a green Today marker with the machine’s gray desktop accent. The revised renderer uses the desktop palette for Today and the off-hours background.

## Contrast in the running app

I captured the native demo at 1890 × 992 in all four appearance settings. For the two System modes the app read the machine’s KDE color configuration and portal settings using its normal desktop theme reader. The following foreground-to-background ratios use the exact colors returned by Qt. Event minima cover all four account families, their three shades, hover and past-event text. The focus ring has its own separating stroke. The reference kit’s contrast audit reported zero failures.

| Theme | Event text minimum | Today numeral | Secondary card text | Focus ring on grid | Sidebar check minimum |
| --- | ---: | ---: | ---: | ---: | ---: |
| Dark | 7.05 | 7.07 | 12.47 | 5.89 | 3.64 |
| Light | 7.02 | 7.12 | 12.18 | 5.52 | 3.52 |
| Desktop dark | 7.05 | 7.38 | 12.71 | 10.51 | 3.70 |
| Desktop light | 7.02 | 7.38 | 11.87 | 6.48 | 3.48 |

The compact title and event block use the bundled Geist family at 24 px and 12 px respectively. Times remain subordinate to titles. The expanded attendee list leaves room for the date, event duration, meeting control and primary action at both reviewed sizes. Month overflow presents the full titles in a wider list. [Dark compact editor at 1280 × 800](../../design/references/calendar/native-interactions/compact-edit-dark-1280x800.png) · [Desktop-light editor at 1890 × 992](../../design/references/calendar/native-interactions/compact-edit-desktop-light-1890x992.png) · [Month overflow](../../design/references/calendar/native-interactions/month-overflow-dark-1280x800.png)

## Keyboard and accessible names

In Qt, the title and guest input exposed explicit names. The schedule control exposed “Change start” and the entire date and time. The attendee control exposed its count and expanded state. Tab moved from the editable title to the schedule. Escape restored focus to the original event. The native Month test passed overflow selection and keyboard focus restoration. The product walkthrough passed organizer status, guest editing, provider join recovery and editor cancellation. This review covered Qt accessibility properties and focus behavior. Actual screen-reader speech, large-text display settings and additional OS palettes were outside the run.

The [full product acceptance record](calendar-product-acceptance.md) tracks the remaining provider, recurrence, offline, reminder and performance requirements. This visual review covers the implemented calendar surfaces.

## Compact edit and pointer placement

My UX score for this interaction is **9.7/10**. At 1280 × 800 an off-center click at (313, 249) opened the 364 px card at (325, 249). A Sunday event opened the card on its left and kept it inside the window. The event remained selected, initial focus went to the title, and Escape restored focus to the event. In the native demo I saved a guest and a Meet request, reopened the event, replaced the guest, and confirmed the pending Meet remained attached.

Opening a recurring Standup exposed “Edit this occurrence” in details and “Changes apply only to this occurrence” in the editor. A native fixture also checked the generic single-event message on older cached records and its absence on verified standalone events. This supports single-occurrence editing. The whole-series and following-occurrences options remain open product requirements. [Native recurring edit](../../design/references/calendar/native-interactions/recurring-occurrence-edit-dark-1280x800.png)

## Create and Edit form alignment

Both cards use a 20 px inset. The date, clock, repeat setting, guest address and Meet action start 48 px from the card’s left edge. The title uses 24 px Geist semibold, controls use 13 px, and the duration uses 12 px. Native captures show matching title, date and time pixels between the two cards in each theme. Typing the first guest character keeps the placeholder baseline. The previous build moved the text up 7 px.

The product walkthrough covered a long calendar name and account at 800 × 620. The selector leaves 8 px before Close. At a 238 px card width, custom weekdays wrap and the count stays beside “occurrences”. The keyboard walkthrough saved a biweekly series. [Dark native comparison](../../design/references/calendar/native-interactions/calendar-form-comparison-dark.png) · [Light native comparison](../../design/references/calendar/native-interactions/calendar-form-comparison-light.png)
