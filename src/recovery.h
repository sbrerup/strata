#pragma once
#include "world.h"
#include <QLockFile>
#include <QThreadPool>

struct Editor;

// Keeps a copy of unsaved work in the app's data folder and offers it after a
// crash or power cut. Saving, discarding or closing the project removes it.
class Recovery final : public QObject {
    struct State {
        qint64 revision;
        QString title, author, description, path;
        int dataVersion;
        bool operator==(const State &) const = default;
    };
    Editor &editor;
    QDir folder;
    // Each window owns one copy. Its lock tells other windows to leave it alone.
    QString name;
    std::unique_ptr<QLockFile> lock;
    std::optional<State> kept, pending;
    // Owned here and only read by the writer, so shared sections stay unchanged.
    std::optional<World> writing;
    bool discard = false, warned = false;
    qint64 duration = 0;
    QElapsedTimer rest;
    QTimer timer;
    QThreadPool writer;
    State current() const;
    std::unique_ptr<QLockFile> claim(const QString &id) const;
    void finished(const QString &error, qint64 elapsed);
    void remove();

  public:
    Recovery(Editor &editor, const QString &folder);
    ~Recovery() override;
    static QString location();
    void update();
    void clear();
    void offer();
    bool busy() const { return writing.has_value(); }
};
