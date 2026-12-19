#pragma once
#include "world.h"
struct Editor;

struct MergeConflict {
    QString key, description, ours, theirs;
    std::optional<Pos> position;
};
struct MergePlan {
    World result;
    QList<MergeConflict> conflicts;
    QList<Pos> remote;
    qint64 incoming = 0;
};
MergePlan mergeDrafts(const World &ours, const World &theirs, const QMap<QString, bool> &takeIncoming = {});
void showTeam(Editor &editor);
void leaveTeam(Editor &editor);
void shareDraft(Editor &editor, QString folder, QString author);
void syncDraft(Editor &editor);
