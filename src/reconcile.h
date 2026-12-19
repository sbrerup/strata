#pragma once
#include "world.h"

struct Editor;
struct Survey;
enum class Completion { Complete, Outstanding, Different, Conflict, NewOnSite };
enum class Decision { Review, Repair, Preserve, Adopt, Clear };

struct SiteDifference {
    Pos pos;
    Completion status;
    Decision decision = Decision::Review;
    bool protectedCell = false;
    bool objects = false, mayAdd = false, withdrawn = false;
    int change = -1;
    bool included() const {
        return change < 0 && (status == Completion::Outstanding || decision == Decision::Repair);
    }
};

struct ObjectChange {
    Tag agreed, incoming, proposed;
    int index; // Exact occurrence in the immutable incoming snapshot.
    bool ambiguous = false;
    bool removal() const { return !proposed.type; }
    QString instructions() const;
    QByteArray fingerprint() const;
};

struct SiteReview {
    World agreed, incoming;
    QString snapshot, approval;
    QList<SiteDifference> cells;
    Map<std::array<Tag, 3>> furniture; // Agreed, incoming and proposed groups by attachment cell
    QList<ObjectChange> changes;       // Always excluded from additive schematics
    Tag installed = Tag::array();      // Design and observed identities for the next agreed baseline
    std::array<qint64, 5> counts{};
    qint64 work = 0;
    bool approved = false;
};

QString recordSurvey(World &w, const World &incoming, Pos anchor, int orientation = 0);
bool hasInstalledObjects(const World &w);
Tag retainedSurveyEntities(const World &w, const Survey &site);
SiteReview reconcileSite(const World &w);
void resolveSite(World &w, const SiteReview &review, const QList<int> &rows, Decision decision);
void agreeSurvey(World &w);
World remainingWork(const World &w);
QByteArray workInventory(const World &package);
World correctedSurveyCopy(const World &w);
QString issueWork(World &w);
void showReconciliation(Editor &e);
