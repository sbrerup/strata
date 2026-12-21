#pragma once
#include "assistagent.h"
#include <QLocalServer>

struct Editor;

namespace assist {
// Optional, document-scoped bridge. The client can read a snapshot and leave a
// proposal for the desktop's normal review. It has no apply or filesystem tools.
class LocalAgent final : public QObject {
    Editor &editor;
    QLocalServer listener;
    QSet<QLocalSocket *> clients;
    QString key;
    QString invitation;
    QElapsedTimer invited;
    AgentSession session;
    QString reviewId;
    QJsonObject lastReview;
    qint64 reviewRevision = 0;
    QByteArray camera;
    QString viewId;
    QSize imageSize;
    QElapsedTimer window;
    int calls = 0;
    void receive(QLocalSocket *client);
    void connectClient(QLocalSocket *client);
    void expireSnapshot();
    void sync();
    QJsonObject view(const QJsonObject &args);

  public:
    explicit LocalAgent(Editor &editor, QObject *parent);
    ~LocalAgent() override;
    void start();
    void stop();
    QString invite();
    bool active() const { return listener.isListening(); }
    void invalidateIfChanged();
    const QString &code() const { return key; }
    QString inspectCommand() const;
    bool ready() const;
    QJsonObject takeProposal();
    void finishReview(const Preview *applied = nullptr, bool revised = false);
    std::function<void()> changed;
};

QJsonObject editorMcpConfig();
QString editorCodexSetup();
QString editorClaudeSetup();
QJsonObject callLive(const QString &code, const QString &name, const QJsonObject &args);
QJsonObject pairEditor(const QString &invitation, QString &sessionKey);
} // namespace assist
