---
id: P4
title: QML component library
---

## Goal
Port every Hushbox UI component to QML after the spike says go. Each QML component matches its React reference in every state and theme.

## Scope
All components in `design/system/components/index.d.ts` that the spike (HB-017, HB-024) does not port.

## Decisions
- One QML file for each component, in the module from HB-015. Components read only `Theme` tokens: no literal colors, sizes or durations.
- Small parts first. A larger part is built from the smaller ones, never copied.
- Each component has a gallery entry with all its states. The HB-023 harness compares it with the React reference in all four themes.
- Keyboard and accessibility (Accessible.role, name, focus order) are part of each component, not a later pass.
