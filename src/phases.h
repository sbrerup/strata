#pragma once
#include "planning.h"

enum class PhaseScope { All, Blocks, Furnishings };
// Phase regions are snapshots in project coordinates. Parts remain independently editable.
struct BuildPhase {
    QString name, crew;
    QList<Box> areas; // An empty list assigns all remaining work in this scope.
    PhaseScope scope = PhaseScope::All;
    bool operator==(const BuildPhase &) const = default;
};
struct Furnishing {
    Pos at;
    QString category, item, instruction;
    int quantity = 1;
    int phase = -1;
    QString crew, phaseName;
    int index = -1; // Container slot or sign face (0 front, 1 back).
};
QList<Furnishing> furnishingTasks(const World &w, std::optional<Box> area = {}, int limit = 0);
struct PhasePlan {
    QList<BuildPhase> rows;
    bool prioritize = false;
    bool operator==(const PhasePlan &) const = default;
};
struct PhaseReview {
    QString revision;
    qint64 gaps = 0, duplicates = 0;
    QList<qint64> assigned, overlaps;
    std::optional<Pos> gap, conflict;
    QMap<QString, MaterialPlan> crews;
    QList<Furnishing> tasks;
    QList<qint64> assignedTasks;
    qint64 missingTasks = 0, repeatedTasks = 0;
    bool priorityApproved = false;
    bool ready(const PhasePlan &p) const {
        return !gaps && !missingTasks && (!(duplicates || repeatedTasks) || p.prioritize);
    }
};

PhasePlan readPhases(const World &w);
void setPhases(World &w, const PhasePlan &plan);
PhasePlan phasesFromParts(const World &w);
PhasePlan splitPhases(Box area, int axis);
PhaseReview auditPhases(const World &w, const PhasePlan &plan);
QByteArray crewInventory(const PhaseReview &review);
int printPhases(QIODevice &device, const World &w, const PhasePlan &plan);
void showPhases(Editor &e);
