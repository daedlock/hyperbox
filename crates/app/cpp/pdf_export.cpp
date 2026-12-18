#include "pdf_export.h"

#include <QtCore/QFileInfo>
#include <QtCore/QMarginsF>
#include <QtGui/QFont>
#include <QtGui/QPageLayout>
#include <QtGui/QPageSize>
#include <QtGui/QPdfWriter>
#include <QtGui/QTextDocument>

rust::String hyperbox_app_render_html_to_pdf(const QString &html, const QString &outputPath) {
    if (outputPath.trimmed().isEmpty()) {
        return rust::String("No output file path provided.");
    }

    QPdfWriter writer(outputPath);
    writer.setPageSize(QPageSize(QPageSize::A4));
    writer.setPageOrientation(QPageLayout::Portrait);
    writer.setPageMargins(QMarginsF(16, 16, 16, 16), QPageLayout::Millimeter);
    writer.setResolution(96);

    QTextDocument doc;
    QFont defaultFont(QStringLiteral("Sans Serif"), 10);
    doc.setDefaultFont(defaultFont);
    doc.setHtml(html);

    const QRectF paintRect = writer.pageLayout().paintRectPoints();
    doc.setPageSize(paintRect.size());
    doc.print(&writer);

    QFileInfo info(outputPath);
    if (!info.exists() || info.size() == 0) {
        return rust::String("Could not write the PDF file.");
    }
    return rust::String();
}
