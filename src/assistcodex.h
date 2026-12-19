#pragma once
#include <QJsonArray>
#include <QJsonObject>
#include <QObject>
#include <QProcess>
#include <QTemporaryDir>
#include <QTimer>
#include <functional>
#include <memory>
struct World;

namespace assist {
struct PlanningTools;
// One app-server process per connection check or consented proposal.
// The account contains display and identity fields only. Codex owns authentication.
class CodexCall final : public QObject {
  public:
    using Done = std::function<void(QJsonObject account, QString answer, QString error)>;
    explicit CodexCall(QObject *parent);
    ~CodexCall() override;
    void start(QJsonObject account, QString instructions, QJsonArray input, Done done,
               std::function<void(QString)> status = {}, const World *project = nullptr);
    QJsonObject testedPlans() const;
    void cancel();

  private:
    std::unique_ptr<PlanningTools> tools;
    QTemporaryDir directory;
    QProcess server;
    QTimer timeout, workspaceWait;
    Done done;
    std::function<void(QString)> status;
    QJsonObject expected, verified;
    QJsonArray input;
    QByteArray startupLog;
    QString instructions, pending, loginId, threadId, turnId, answer;
    int number = 0;
    bool loginRequested = false, retriedWorkspace = false;
    void request(const QString &method, QJsonObject params);
    void read();
    void toolCall(const QJsonObject &message);
    void response(const QString &method, const QJsonObject &result);
    void notification(const QString &method, const QJsonObject &params);
    void completeTurn(const QJsonObject &turn);
    void finish(QString error = {});
    void stop();
};
} // namespace assist
