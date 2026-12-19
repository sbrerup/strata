#pragma once
#include "world.h"
#include <QImage>

struct Editor;

struct LayerIndex {
    QList<int> levels;
    QHash<Id, int> symbols;
    // Blocks with implicit defaults share a legend entry with explicit equivalents.
    QHash<Id, Id> equivalent;
};

struct LayerSheet {
    Box area;
    qint64 count = 0;
    QList<Id> types;
    QHash<Id, qint64> quantities;
    QVector<Id> cells;
    QVector<Id> below;
    bool cropped = false;
    Id at(int x, int z) const;
    Id belowAt(int x, int z) const;
    void showBelow(const World &w, bool visible);
};

QString layerState(Id id);
LayerIndex indexLayers(const World &w, Box area);
LayerSheet readLayer(const World &w, Box area, int y, const LayerIndex &index);
QImage layerImage(const LayerSheet &sheet, const LayerIndex &index, QString title);
void showLayerPlan(Editor &e);
