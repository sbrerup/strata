#pragma once
// Included by world.h after Box and Transform. A block always takes priority.
// A covered empty cell means "clear". Everything else is left alone.
struct IntentRegion {
    QString name;
    Box area;
    // No mask means the entire box, including its empty margins. Irregular
    // Axiom sections use one bit per cell in the same X, Z, Y order as NBT.
    QBitArray mask = {};
    bool covers(Pos p) const;
    bool operator==(const IntentRegion &) const = default;
};

struct PlacementIntent {
    QList<IntentRegion> regions;
    bool empty() const { return regions.empty(); }
    Box bounds() const;
    bool clears(Pos p) const;
    void mark(Box area, bool clear, QString name = {});
    PlacementIntent clipped(Box area, Pos offset = {}) const;
    void translate(Pos delta);
    void transform(Pos size, Transform t);
    void append(const PlacementIntent &other);
    bool operator==(const PlacementIntent &) const = default;
};

struct World;
Box deliveryBounds(const World &w);
qint64 clearCount(const World &w, Box area);
Map<QBitArray> coverageSections(const PlacementIntent &intent, Box area);
