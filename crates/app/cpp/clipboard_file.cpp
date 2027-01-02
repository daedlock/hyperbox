#include "clipboard_file.h"

#include <future>
#include <memory>
#include <optional>
#include <thread>

#include <QtCore/QDir>
#include <QtCore/QFile>
#include <QtCore/QHash>
#include <QtCore/QJsonArray>
#include <QtCore/QJsonDocument>
#include <QtCore/QMetaObject>
#include <QtCore/QMimeData>
#include <QtCore/QMimeDatabase>
#include <QtCore/QMutex>
#include <QtCore/QPointer>
#include <QtCore/QTemporaryDir>
#include <QtCore/QThreadPool>
#include <QtCore/QUrl>
#include <QtCore/QUuid>
#include <QtGui/QClipboard>
#include <QtGui/QGuiApplication>
#include <QtGui/QImageReader>
#include <QtGui/QPixmap>

void hyperbox_app_copy_file(const QString &path, bool image)
{
    // The image decodes on its own thread; the clipboard is set on the GUI thread.
    std::thread([path, image] {
        QImage decoded;
        if (image) {
            QImageReader reader(path);
            // Upright, as the previewer shows it.
            reader.setAutoTransform(true);
            // The same limit as the previewer (S8): no image over 100 megapixels is decoded.
            const QSize size = reader.size();
            if (size.isValid() && qint64(size.width()) * size.height() <= 100'000'000)
                decoded = reader.read();
        }
        QPointer<QCoreApplication> app = QCoreApplication::instance();
        if (!app)
            return;
        QMetaObject::invokeMethod(app, [path, decoded] {
            const QUrl url = QUrl::fromLocalFile(path);
            auto *data = new QMimeData;
            data->setUrls({url});
            data->setData(QStringLiteral("x-special/gnome-copied-files"),
                          QByteArrayLiteral("copy\n") + url.toEncoded());
            if (!decoded.isNull())
                data->setImageData(decoded);
            QGuiApplication::clipboard()->setMimeData(data);
        }, Qt::QueuedConnection);
    }).detach();
}

namespace {

// The pasted pictures: their folder, and by path the files that the workers still write. A worker
// drops its picture and its entry when the file is there. The pool is last: when the process ends it
// waits for its workers, before the rest goes.
struct Pastes
{
    std::optional<QTemporaryDir> folder;
    QMutex lock;
    QHash<QString, std::shared_future<void>> writes;
    QThreadPool workers;
};
Pastes &pastes()
{
    static Pastes all;
    return all;
}

} // namespace

void hyperbox_app_finish_paste(const QString &path)
{
    // A copy: nothing waits for this thread when the process ends, and `pastes` can go before it.
    std::shared_future<void> write;
    {
        const QMutexLocker lock(&pastes().lock);
        write = pastes().writes.value(path);
    }
    if (write.valid())
        write.wait();
}

QString hyperbox_app_clipboard_attachments()
{
    const QMimeData *data = QGuiApplication::clipboard()->mimeData();
    if (!data)
        return {};

    QList<QUrl> urls = data->urls();
    if (urls.isEmpty() && data->hasFormat(QStringLiteral("x-special/gnome-copied-files"))) {
        const QList<QByteArray> lines = data->data(QStringLiteral("x-special/gnome-copied-files")).split('\n');
        for (qsizetype index = 1; index < lines.size(); ++index)
            urls.append(QUrl::fromEncoded(lines.at(index).trimmed()));
    }
    QJsonArray localFiles;
    for (const QUrl &url : urls) {
        if (url.isLocalFile())
            localFiles.append(url.toString(QUrl::FullyEncoded));
    }
    if (localFiles.isEmpty() && data->hasImage()) {
        const QVariant value = data->imageData();
        QImage image = qvariant_cast<QImage>(value);
        if (image.isNull())
            image = qvariant_cast<QPixmap>(value).toImage();
        if (image.isNull())
            return {};

        // Each paste keeps its own image.png until the asynchronous draft copy has finished.
        // QTemporaryDir creates the parent owner-only and removes all snapshots on process exit.
        std::optional<QTemporaryDir> &snapshots = pastes().folder;
        if (!snapshots)
            snapshots.emplace(QDir::tempPath() + QStringLiteral("/hyperbox-paste-XXXXXX"));
        if (!snapshots->isValid())
            return {};
        const QString subdir = QUuid::createUuid().toString(QUuid::WithoutBraces);
        const QDir parent(snapshots->path());
        if (!parent.mkdir(subdir))
            return {};
        const QString path = parent.filePath(subdir + QStringLiteral("/image.png"));
        // On a worker: a large picture takes most of a second. The file gets its name when it is
        // whole, so nothing reads half of it.
        Pastes &all = pastes();
        const auto written = std::make_shared<std::promise<void>>();
        {
            const QMutexLocker lock(&all.lock);
            all.writes.insert(path, written->get_future().share());
        }
        all.workers.start([&all, written, image, path] {
            const QString part = path + QStringLiteral(".part");
            if (image.save(part, "PNG"))
                QFile::rename(part, path);
            {
                const QMutexLocker lock(&all.lock);
                all.writes.remove(path);
            }
            written->set_value();
        });
        localFiles.append(QUrl::fromLocalFile(path).toString(QUrl::FullyEncoded));
    }
    return localFiles.isEmpty() ? QString() : QString::fromUtf8(QJsonDocument(localFiles).toJson(QJsonDocument::Compact));
}

QString hyperbox_app_file_mime(const QString &path)
{
    return QMimeDatabase().mimeTypeForFile(path).name();
}

void hyperbox_app_copy_text(const QString &text)
{
    QGuiApplication::clipboard()->setText(text);
}

bool hyperbox_app_owns_clipboard()
{
    return QGuiApplication::clipboard()->ownsClipboard();
}
