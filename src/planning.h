#pragma once
#include "world.h"

struct Editor;

// Keys are namespaced IDs for inventory and placed blocks, and instructions for actions.
using Quantities = QMap<QString, qint64>;
struct MaterialPlan {
    Quantities inventory, blocks, actions;
    // Some items have no block of their own, e.g. wheat seeds. Keep a source for the picker.
    QMap<QString, Id> sources;
};

struct BuildIssue {
    Pos pos;
    Id id;
    QString reason;
    bool decay = false;
    std::optional<Pos> excludedNeighbor = {};
};
struct BuildReport {
    qint64 checked = 0, count = 0;
    QList<BuildIssue> issues;
};

QString stateProblem(Id id);
QString stateProblem(const QString &name);
int stackLimit(QString item);
MaterialPlan planMaterials(const QHash<Id, qint64> &counts);
MaterialPlan planMaterials(const World &w, Box area);
enum class CheckScope { Contextual, Standalone };
// A contextual reader may supply the site with proposed edits applied. Standalone
// checks always use the project's own cells inside the requested region.
using SupportLookup = std::function<Id(Pos)>;
BuildReport checkBuild(const World &w, Box area, bool statesOnly = false,
                       CheckScope scope = CheckScope::Contextual, const SupportLookup &context = {},
                       qint64 skip = 0);
void showPlanMaterials(Editor &e);
void showBuildChecks(Editor &e);
bool confirmExportStates(Editor &e, Box area);
// For an active transaction on an unchanged survey. A full delivery audit omits
// this filter and checks the entire baseline against the actual change package.
struct SiteEditScope {
    Set sections;
    QList<const Tag *> retainedObjects;
};
struct SupportFailure : std::runtime_error {
    Pos detail, edit;
    SupportFailure(Pos detail, Pos edit, const QString &message)
        : std::runtime_error(message.toStdString()), detail(detail), edit(edit) {}
};
bool supportsEntity(const Tag &object, Id id);
void validateSurveySupports(const World &baseline, const World &proposed, const QList<Box> &protectedAreas,
                            const SiteEditScope *edit = nullptr);
