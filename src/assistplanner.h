#pragma once
#include <QImage>
#include <QJsonArray>
#include <QJsonObject>
#include <QNetworkReply>
#include <functional>

class QWidget;
struct World;

namespace assist {
// Configure this process only. Neither opening nor saving the dialog sends data.
bool configureModel(QWidget *parent);
QString modelName();
QUrl modelUrl();

// All providers produce candidates for the same local preview and validation pipeline.
QJsonArray localPlans(const QString &prompt, const QJsonObject &context, const QJsonObject &previous = {});
// Follow-ups operate on the draft. A material/style refinement revises its
// steps. A new command appends. Single questions can remain read-only.
QJsonArray followupPlans(const QString &prompt, const World &draft, const QJsonObject &previous,
                         bool returnInspection = false);
// Accept the plan itself or a complete CLI review. Only steps and title are
// reusable. Recompute the report, geometry and any approval on this project.
QJsonObject unwrapPlan(const QJsonObject &input);

// Shared by Codex and custom endpoints. The only image input is a resized, re-encoded PNG.
QString plannerInstructions();
QJsonArray plannerInput(const QString &prompt, const QJsonObject &context, const QJsonObject &previous,
                        const QImage &reference);
QJsonArray decodePlanText(QString content, const QJsonObject &testedPlans = {});

// Use only after the user explicitly selects the configured endpoint. The owner
// controls callback lifetime. Abort the returned reply to cancel. A configuration
// error calls done immediately and returns nullptr. An injected transport
// remains owned by the caller (used for offline protocol tests).
QNetworkReply *requestPlans(QObject *owner, const QString &prompt, const QJsonObject &context,
                            const QJsonObject &previous, const QImage &reference,
                            std::function<void(QJsonArray, QString)> done,
                            QNetworkAccessManager *transport = nullptr);
} // namespace assist
