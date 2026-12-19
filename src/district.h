#pragma once
struct Editor;
void showDistrict(Editor &editor);
struct World;
class QJsonObject;
QJsonObject districtContext(const World &w);
QJsonObject reviseDistrict(World &w, const QJsonObject &settings);
