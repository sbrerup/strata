#pragma once
#include "world.h"

namespace assist {
struct GenerationSize {
    Pos minimum, standard;
};
extern const QMap<QString, GenerationSize> generationSizes;

// Add an editable assembly to the caller's staged transaction. The selection
// starts on the floor, with the front facing north (towards negative Z).
void generate(World &w, Box area, const QJsonObject &step);
} // namespace assist
