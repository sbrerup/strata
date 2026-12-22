#pragma once
#include "assistagent.h"
#include <QLocalServer>

struct Editor;

namespace assist {
// Lets agents on this account read the open project and leave a proposal for the
// desktop's normal review. They have no apply or filesystem tools.
class LocalAgent final : public QObject {
    Editor &editor;
    QLocalServer listener;
    QSet<QLocalSocket *> clients;
    AgentSession session;
    QString reviewId;
    QJsonObject lastReview;
    qint64 reviewRevision = 0;
    QByteArray camera;
    QString viewId;
    QSize imageSize;
    QElapsedTimer window;
    int calls = 0;
    bool joined = false;
    // Agents find this window through a file named after its session.
    QString announcement;
    void announce();
    void follow();
    bool eventFilter(QObject *object, QEvent *event) override;
    void receive(QLocalSocket *client);
    void connectClient(QLocalSocket *client);
    void expireSnapshot();
    void sync();
    QJsonObject view(const QJsonObject &args);

  public:
    explicit LocalAgent(Editor &editor, QObject *parent);
    ~LocalAgent() override;
    // The builder's choice for every window and project. On until turned off.
    bool allowed() const;
    void allow(bool on);
    void start();
    void stop();
    bool active() const { return listener.isListening(); }
    // An agent has read this project.
    bool connected() const { return joined; }
    void invalidateIfChanged();
    bool ready() const;
    QJsonObject takeProposal();
    void finishReview(const Preview *applied = nullptr, bool revised = false);
    std::function<void()> changed;
};

QJsonObject editorMcpConfig();
QString editorCodexSetup();
QString editorClaudeSetup();
// Finds the project in the window the builder used last.
QString openSession();
QJsonObject callLive(const QString &session, const QString &name, const QJsonObject &args);
} // namespace assist
