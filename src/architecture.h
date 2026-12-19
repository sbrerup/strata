#pragma once
#include "world.h"
struct Editor;
enum class ResizeMode { Repeat, Stretch, Roof };
struct Dimensions {
    Box area;
    int axis = 0, fixedStart = 1, fixedEnd = 1, bay = 3, length = 11;
    ResizeMode mode = ResizeMode::Repeat;
    bool detach = false;
    bool centerLinked = true;
};
struct ResizeResult {
    World model;
    Box area;
    int bays = 0, leftover = 0;
    QList<Box> linkedRegions;
    QStringList links;
    int preserved = 0;
};
ResizeResult resizeDesign(const World &w, const Dimensions &spec);
void showArchitecture(Editor &e);
