#pragma once
#include "world.h"

namespace assist {
struct Preview;
// Bounded spatial reads. No selection change, project metadata or raw NBT.
QJsonObject readRegion(const World &w, Box area, const QJsonObject &args, const Preview *draft = nullptr);
QJsonObject lookupBlocks(const QJsonObject &args);
QJsonObject projectSummary(const World &w);
QJsonObject designDiff(const World &from, const World &to);
} // namespace assist
