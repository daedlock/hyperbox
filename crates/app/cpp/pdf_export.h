#pragma once

#include <QtCore/QString>

#include "rust/cxx.h"

// Renders print-ready HTML to a PDF file at `outputPath` using QtGui's QPdfWriter and
// QTextDocument. Returns an empty string on success, or an error message on failure.
rust::String hyperbox_app_render_html_to_pdf(const QString &html, const QString &outputPath);
