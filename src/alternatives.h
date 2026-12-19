#pragma once
#include "world.h"
struct Editor;
void showAlternatives(Editor &editor);

struct WalkOptions {
    bool openDoors = true;
    bool ladders = true;
};
struct WalkRoute {
    int floors = 0, interior = 0, stairs = 0, blocked = 0, columns = 0, repeated = 0;
    int length = -1, vertical = 0;
    QList<Pos> path, uncertain;
    std::optional<Pos> obstacle;
    QString reason;
};
WalkRoute traceRoute(const std::function<Id(Pos)> &get, Box area, Pos start, Pos finish,
                     WalkOptions options = {});
void showRoute(Editor &editor, const WalkRoute &route);
