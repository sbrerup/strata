#pragma once
#include "world.h"

namespace assist {
inline const QString symbols = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
QString material(QString id);
QString shapeClass(const QString &id);
bool buildingMaterial(QString id);
bool drawable(QString id);
QString validatedState(QString name);
// A plain ID matches all states. Named properties match resolved values,
// including Java defaults omitted by the file format.
struct BlockFilter {
    explicit BlockFilter(QString query);
    QString id;
    Props required;
    bool matches(Id block);

  private:
    QHash<Id, bool> cache;
};
Id drawingBlock(QString stateName);
QJsonObject editDetail(World &w, const World &source, Map<Tag> &reviewed, Box &area, const QJsonObject &step);
QJsonObject nativeEdit(World &w, Box &area, const QJsonObject &step);
} // namespace assist
