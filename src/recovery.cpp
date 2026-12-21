#include "recovery.h"
#include "editor.h"
#include "metadata.h"
#include <QStandardPaths>

namespace {
constexpr int interval = 5000;
constexpr qint64 pause = 20000;
constexpr auto origin = "Recovery"; // Where the project was saved. Only in the copy.
} // namespace

QString Recovery::location() {
    return QStandardPaths::writableLocation(QStandardPaths::AppLocalDataLocation) + "/recovery";
}

Recovery::Recovery(Editor &e, const QString &path) : editor(e), folder(path) {
    writer.setMaxThreadCount(1);
    writer.setThreadPriority(QThread::LowPriority);
    connect(&timer, &QTimer::timeout, this, [this] {
        // Leave the disk alone most of the time, even when a project is slow to write.
        if (!rest.isValid() || rest.elapsed() >= std::max(pause, duration * 10))
            update();
    });
    timer.start(interval);
}

Recovery::~Recovery() {
    writer.waitForDone();
    if (discard)
        remove();
}

Recovery::State Recovery::current() const {
    const auto &w = editor.w;
    return {w.revision, w.title, w.author, w.description, editor.projectPath, w.dataVersion};
}

std::unique_ptr<QLockFile> Recovery::claim(const QString &id) const {
    auto result = std::make_unique<QLockFile>(folder.filePath(id + ".lock"));
    result->setStaleLockTime(0); // Only the end of its program releases a lock.
    return result->tryLock() ? std::move(result) : nullptr;
}

void Recovery::update() {
    if (writing || editor.w.active)
        return;
    if (!editor.modified()) {
        clear();
        return;
    }
    auto state = current();
    if (kept == state)
        return;
    if (!lock) {
        auto id = metadata::uid();
        if (folder.mkpath("."))
            lock = claim(id);
        if (!lock) {
            finished("Cannot write to " + QDir::toNativeSeparators(folder.path()), 0);
            return;
        }
        name = id;
    }
    pending = std::move(state);
    writing = metadata::snapshot(editor.w);
    writing->bounds(); // Fill the lazy section bounds before sharing them.
    writing->extensions[origin]["Path"] = editor.projectPath;
    writer.start([this, path = folder.filePath(name + ".strata"), &project = std::as_const(*writing)] {
        QElapsedTimer clock;
        clock.start();
        QString error;
        try {
            const auto data = projectBytes(project);
            QSaveFile file(path);
            if (!file.open(QIODevice::WriteOnly) || file.write(data) != data.size() || !file.commit())
                error = file.errorString();
        } catch (const std::exception &ex) {
            error = QString::fromUtf8(ex.what());
        }
        QMetaObject::invokeMethod(this, [this, error, elapsed = clock.elapsed()] { finished(error, elapsed); });
    });
}

void Recovery::finished(const QString &error, qint64 elapsed) {
    writing.reset();
    duration = elapsed;
    rest.start();
    if (discard) {
        remove();
        return;
    }
    if (error.isEmpty())
        kept = std::exchange(pending, {});
    else if (!warned)
        editor.notify("Cannot keep a recovery copy    ·    " + error);
    warned = !error.isEmpty();
}

void Recovery::clear() {
    kept.reset();
    discard = writing.has_value();
    if (!discard)
        remove();
}

void Recovery::remove() {
    discard = false;
    if (!lock)
        return;
    QFile::remove(folder.filePath(name + ".strata"));
    lock.reset();
    name.clear();
}

void Recovery::offer() {
    for (const auto &entry : folder.entryInfoList({"*.strata"}, QDir::Files, QDir::Time)) {
        const auto id = entry.completeBaseName();
        auto claimed = claim(id);
        if (!claimed)
            continue; // Another window is still using it.
        World project;
        try {
            QFile file(entry.filePath());
            if (!file.open(QIODevice::ReadOnly))
                fail(file.errorString());
            project = loadProjectBytes(file.readAll());
        } catch (const std::exception &) {
            // Keep the only copy, but stop offering what cannot be opened.
            QFile::rename(entry.filePath(), folder.filePath(id + ".unreadable"));
            editor.notify("A recovery copy cannot be opened    ·    Kept in " +
                          QDir::toNativeSeparators(folder.path()));
            continue;
        }
        const auto path = project.extensions.take(origin).text("Path");
        QMessageBox box(QMessageBox::Question, "Recover unsaved work",
                        "Strata closed before “" + project.title + "” was saved.", QMessageBox::NoButton,
                        &editor);
        box.setObjectName("recovery");
        box.setInformativeText(
            "Recover the copy from " + QLocale().toString(entry.lastModified(), QLocale::ShortFormat) + "?" +
            (path.isEmpty() ? QString()
                            : "\n\nYour saved file stays as it is until you save:\n" +
                                  QDir::toNativeSeparators(path)));
        auto recover = box.addButton("Recover", QMessageBox::AcceptRole);
        auto erase = box.addButton("Delete copy", QMessageBox::DestructiveRole);
        auto later = box.addButton("Not now", QMessageBox::RejectRole);
        box.setDefaultButton(recover);
        box.setEscapeButton(later);
        box.exec();
        if (box.clickedButton() == erase) {
            QFile::remove(entry.filePath());
            continue;
        }
        if (box.clickedButton() == recover) {
            editor.load(std::move(project), path);
            editor.metaDirty = true;
            editor.updateUi();
            // Keep this copy until the project is saved or discarded.
            name = id;
            lock = std::move(claimed);
            kept = current();
            editor.notify("Recovered unsaved work    ·    Save to keep it");
        }
        return;
    }
}
