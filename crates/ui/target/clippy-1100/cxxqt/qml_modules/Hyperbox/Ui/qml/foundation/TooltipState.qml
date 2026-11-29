pragma Singleton
import QtQuick

// Shared by every Tooltip: while one is open, the next opens at once (0 ms hand-off, README motion
// table), so keyboard users see every key as they Tab.
QtObject {
    property int open: 0
}
