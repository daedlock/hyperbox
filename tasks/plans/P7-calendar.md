---
id: P7
title: Calendar — fixes and motion after the first build
---

## Goal
The calendar from commit `8d1f0e3d` works and feels like one continuous surface. Every change of view, range, scope and event explains where things went, at the display refresh, and never blocks input. The spec is the motion table M1–M18 in `product/journeys/calendar.md`; the rules are in ADR 0012.

## Why (CTO review, 2026-11-14)
The owner said the change between Day, Week and Month is not fluid or consistent. The review of the QML found:
- M5 (Day / Week / Month) has no transition. The views show and hide at once, the Month view is made and destroyed on each switch, and the new layout shows before the new data arrives (two jumps).
- `selectDate` always starts a 24 px sideways push, also for a view switch, Today on the visible week and a mini-month date.
- M1 and M2 move only the hour grid. The day header, the all-day lane and the title jump. Month steps have no motion.
- A new step restarts the push from 24 px; it does not start from the value on screen. Auto-repeat keys animate.
- M6, M7, M12, M14, M15 and M17 are not built. M11 (drag to move or resize) is not built as a feature.
- Easing is mixed (`Easing.OutCubic` and Theme curves). The workspace switch, the dock and the quick card animate on the GUI thread (`NumberAnimation`), against ADR 0012.
- Month "open day" assigns the read-only `viewMode` (`CalendarWeekPage.qml:921`): a dead click.

## Decisions (CTO, 2026-11-14)
- **One range-transition controller.** All range and view motion goes through it. It keeps the old frame on screen until the new range has data, then runs one motion. It retargets from the value on screen. It uses Animators and the Theme durations and curves only.
- **A range view is one item.** The day header, the all-day lane and the hour grid move together as one container (one transform). Week and day use the same item; Month is a second item that stays alive after its first use.
- **Each layer holds its own snapshot.** The outgoing layer keeps the events it showed (a frozen copy) while the incoming layer binds to the new data. No `layer.enabled`, no `ShaderEffectSource` (ADR 0012).
- **The motion studies are the reference.** `design/review/cal_motion_scenes.js` and the frame strips in `design/references/calendar/review/motion/`. No new design round is needed for M1–M18. A difference between QML and a study is a QML bug.
- **One commit (owner, 2026-11-14: "make 1 commit that fixes and targets all calendar stuff to make it perfect").** All fixes, all motion, the offline queue and drag go in one task, HB-155, and land as one commit on `main`. Three builders work in parallel by area (engine, offline queue, QML); the CTO joins their branches and squashes them.
- **Not in this commit:** typed bridge data in place of the week JSON (HB-103) and a visual "pending" state for queued edits (it needs an artboard first).

## Verification (all slices)
- Builders follow CLAUDE.md: `cargo fmt`, the one QML test they write, and the running app. No bench, qml_diff or fidelity runs until the owner asks.
- Each slice gives frame strips: `hushbox-capture` with a driver QML that starts the motion and grabs 12 frames, full and reduced motion, dark and light. The owner sees the strips beside the matching study before the merge (owner rule, 2026-11-13).
- The CTO runs the 240 Hz bench (ADR 0012, 300-event week) once at the end of the plan, when the owner asks for checks.
