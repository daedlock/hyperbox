#pragma once
// macOS: bold text in Chinese, Japanese, Korean, Arabic, Hebrew, Thai and the other scripts that Geist
// does not have. Gives Qt the Medium, Semibold and Bold cuts of the system fonts that draw them. Call on
// the GUI thread, after the QGuiApplication exists and before the first text.
void hyperbox_app_add_bold_scripts();
