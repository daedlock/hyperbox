#pragma once

// Adds every .ttf in the Qt resources (the bundled Geist faces) to the application font database.
// Call after the QGuiApplication exists.
void hyperbox_register_fonts();
