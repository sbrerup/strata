#pragma once
#include "alternatives.h"
#include <QImage>
struct Editor;
struct Assets;

namespace assist {
// A plan is {title:string, steps:[step,...]} (up to 12 ordered milestones).
// See assistschema.cpp for all operation fields and validation.
// Context: title, blocks, bounds, selection (null or box), scope (box), dimensions [x,y,z],
// parts [{name,uid,area,copies:number}], materials {id:count}, prices {id:unitPrice},
// protected [box,...], memory {style,palette,brief,decisions} (strings).
QJsonObject context(const World &w, std::optional<Box> materialScope = {});
QJsonObject memory(const World &w);
void setMemory(World &w, const QJsonObject &values);
Pos position(QJsonValue v);
QJsonArray point(Pos p);
QJsonArray bounds(Box b);
Box readBox(QJsonValue v);
int partIndex(const World &w, const QString &name);
int editSource(const World &w, Box area, const QJsonObject &step);
Box partArea(const World &w, const QString &name);
Box visibleBounds(const World &w);
QJsonObject inspect(const World &w, Box area, int sampleLimit = 64, bool includeSurvey = true);
// Read-only checks do not create an edit, diff the entire project or disturb a draft.
QJsonObject check(const World &w, Box area, bool standalone = false, bool summary = false);
QJsonObject route(const World &w, Box &area, const QJsonObject &step, WalkRoute &walk);
struct Preview {
    World baseline;
    World model;
    QJsonObject plan, report; // report includes added, removed, replaced, issues, milestones
    QList<Pos> changed;
    // The viewport highlights the first 2,048 cells. Keep the complete diff as
    // section masks so an agent can page through every change without rescan.
    struct SectionDiff {
        Pos key;
        QBitArray mask;
        int count = 0;
    };
    QList<SectionDiff> sections;
    QList<WalkRoute> routes;
    QList<int> linkedCopies; // Editable copies at each step, before later steps change the parts.
    Box extent;
    bool editable = false;
    qint64 revision = 0, serial = 0;
    std::optional<Box> selection;
};
Preview preview(const World &world, const QJsonObject &plan);
// Accept the UTF-16 that Windows PowerShell writes when output is saved to a file.
QByteArray utf8(const QByteArray &file);
// Called inside an active transaction. Commits and approvals belong to caller.
void accept(World &w, const Preview &proposal);
// Orthographic, headless diagram of proposal or source including the survey.
QImage render(const World &w, Box area, int quarterTurns = 0);
QImage exportPreview(const World &w, Box area, QStringList &warnings);
// Looking from the named direction. Order matches dirs[].
inline const QStringList elevations{"east", "west", "top", "bottom", "south", "north"};
// Probe pixel centers against the same textured surfaces as a render. When
// picks are supplied only their hits are computed and no image is allocated.
struct RenderPick {
    QPoint pixel;
    std::optional<Pos> cell = {};
    glm::vec3 normal = {};
    bool detail = false;
};
QImage render(Assets &assets, const World &w, Box area, QJsonValue view, QSize size,
              QStringList *warnings = nullptr, QList<RenderPick> *picks = nullptr);
} // namespace assist

int runAssistMcp(const QStringList &args);
