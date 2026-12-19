#pragma once
#include "world.h"
struct Assets;
struct Editor;
struct View;
class QPainter;

int emission(Id id);
QColor dye(QString name);
QImage banner(Assets &assets, Id id, const Tag &data);
void showDetailPanel(Editor &editor, int object = -1, std::optional<Pos> target = {});
void drawDetails(QPainter &painter, const View &view);

struct LightReport {
    int checked = 0, below = 0, minimum = 15;
    std::multimap<int, Pos> spots;
};
LightReport lightCheck(Assets &assets, const World &world, Box area, int target);
