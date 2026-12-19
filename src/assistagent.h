#pragma once
#include "assist.h"
#include "blocks.h"

namespace assist {
constexpr int maxRequest = 1024 * 1024;
const QJsonArray &agentTools(bool live = false, bool compact = false);
QJsonObject toolInfo(const QString &name, bool live = false, bool compact = false);
QString agentInstructions(bool live);
bool isBuildPath(const QString &path);
World agentInput(const QString &path, QByteArray *inputDigest = nullptr);
void attachImage(QJsonObject &result, const QImage &image);
// A session owns one replaceable proposal. Tool arguments can never name a file.
// Results use plain JSON, with an optional base64 PNG separated by the MCP adapter.
struct AgentSession {
    World world;
    QString output;
    bool saved = false;
    bool live = false;
    // Installed only by the open editor. Planner snapshots have no access
    // to the current camera, brush or framebuffer.
    std::function<QJsonObject(const QJsonObject &)> editorView;
    Assets *editorAssets = nullptr;
    QString snapshotId;
    std::optional<Preview> draft;
    QString proposalId;
    bool reviewed = false;
    void openFile(const QString &path, QByteArray *inputDigest = nullptr);
    QJsonObject call(const QString &name, QJsonObject args = {});
    void clearDraft();

  private:
    bool fromFile = false;
    std::unique_ptr<Assets> fileAssets;
    Assets &assets();
    Box scope(const World &source, const QJsonObject &args) const;
    QJsonObject propose(const QString &name, QJsonObject args);
    QJsonObject apply(const QJsonObject &args);
};

QString newOutput(const QString &path, const QString &suffix);
void writeNew(const QString &path, const QByteArray &bytes);
} // namespace assist

int runAssistAgent(const QStringList &args);
