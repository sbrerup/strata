#pragma once
#include "world.h"
#include <functional>
struct Editor;
std::optional<World> approvedDesign(const World &w);
void showRevisions(Editor &editor);
QString approvedRevision(const World &w);
std::optional<World> checkpointDesign(const World &w, const QString &id);
struct RevisionDiff {
    qint64 added = 0, removed = 0, updated = 0, changedIntent = 0;
    bool objects = false, parts = false;
    QList<Pos> samples;
    QString summary() const;
};
// Optional visitor receives every changed block or clear cell, including
// those beyond the sample retained for the desktop overlay.
RevisionDiff compareDesigns(const World &from, const World &to, const std::function<void(Pos)> &changed = {});
QString checkpoint(Editor &e, QString name, bool approve);
void restoreCheckpoint(Editor &e, const QString &id);
void adoptGeometry(World &world, const World &replacement);
void recallView(Editor &e, const QString &id);
void pinReview(World &w, Box area, QString note);
QList<QPair<Box, QString>> reviewPins(const World &w);
