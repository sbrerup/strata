#pragma once
#include "world.h"

// Shared by the native detail panel and typed Assist edits.
QString editableTileType(Id id);
int storageCapacity(QString name);
const Tag &signMessages(const Tag &original, const QString &key);
QMap<int, int> storageSlots(const Tag &original, int size); // Slot to item list index.

std::optional<Tag> compatibleTile(Id from, Id to, const Tag *existing);
void checkTileMove(const Tag &data);
Tag transformedTile(Tag data, Transform t);

std::optional<Pos> entityCell(const Tag &entity);
Pos entityNormal(const Tag &entity);
Box entityFootprint(const Tag &entity);
std::optional<Pos> entitySupport(const Tag &entity);
Box entityBounds(const Tag &entities);
bool entityInside(const Tag &entity, Box area);
Tag shiftedEntity(Tag entity, Pos by);
Tag captureEntities(const World &w, Box area);
void removeEntities(World &w, Box area);
void stampEntities(World &w, const Tag &entities, Pos origin, bool duplicate = true);
void transformEntities(Tag &entities, Pos size, Transform t);

struct DetailLoss {
    QList<Pos> cells;
    QList<int> removed;
    QString reason;
    int count() const { return cells.size() + removed.size(); }
};
DetailLoss detailLoss(const World &w, std::optional<Box> transferred = {});
void skipDetailLoss(World &w, const DetailLoss &loss);
