#pragma once
#include "world.h"
struct Editor;
struct Survey {
    World terrain;
    Pos anchor{};
    int orientation = 0;
    QList<Box> protectedAreas;
    QString name;
    Map<QList<size_t>> objectSections; // Occupied cells and support cells, indexed when decoded.
};
using SurveyRef = std::shared_ptr<const Survey>;
SurveyRef siteContext(const World &w);
inline Id siteBlock(const World &w, const Survey *site, Pos p) {
    auto id = w.get(p);
    return id || !site || w.intent.clears(p) ? id : site->terrain.get(p);
}
inline bool isProtected(const Survey *site, Pos p) {
    return site && std::ranges::any_of(site->protectedAreas, [&](Box b) { return b.has(p); });
}
struct SurveyObjects {
    Map<std::array<Tag, 3>> groups; // Agreed, incoming and proposed entities per attachment cell
    Set occupied, additions;
};
SurveyObjects surveyObjects(const World &incoming, const World &proposal, Box scope,
                            const World *previous = nullptr);
QByteArray objectKey(const Tag &objects);
struct SiteChanges {
    qint64 additions = 0, replacements = 0, excavation = 0, fill = 0, entities = 0, same = 0;
    QList<Pos> blocked, conflicts;
    qint64 total() const { return additions + replacements + excavation + fill + entities; }
};
void attachSite(World &w, const World &terrain, Pos anchor, int orientation = 0);
void protectSite(World &w, Box region, bool protect);
SiteChanges siteChanges(const World &w, Box area, World *package = nullptr);
void validateSiteEdit(const World &w);
void showSite(Editor &e);
bool reviewSiteEdit(Editor &e);
