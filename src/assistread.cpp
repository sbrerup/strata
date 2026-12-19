#include "assistread.h"
#include "assist.h"
#include "assistops.h"
#include "district.h"
#include "parts.h"
#include "phases.h"
#include "site.h"
#include "placement.h"
#include "revisions.h"

namespace assist {
namespace {
using Object = QJsonObject;
using Array = QJsonArray;
QString shortId(Id id) {
    auto name = nameOf(id);
    return name.startsWith("minecraft:") ? name.mid(10) : name;
}
void page(Object &result, qint64 total, int start, qsizetype size) {
    result["total"] = total;
    if (start + size < total)
        result["next_offset"] = start + size;
}
Object detailInfo(const World &w, Box area, const Object &args) {
    // Keep the construction manifest's ordering, slot numbering and object
    // anchors. Only expose display fields, never arbitrary NBT or events.
    const auto tasks = furnishingTasks(w, area, 32768);
    int start = args["offset"].toInt(), limit = args["limit"].toInt(32);
    Array rows;
    for (int i = start; i < tasks.size() && rows.size() < limit; ++i) {
        const auto &task = tasks.at(i);
        Object row{{"at", point(task.at)}, {"kind", task.category}, {"item", task.item.left(120)}};
        bool showNote = true;
        if (task.category == "Stock") {
            row["slot"] = task.index;
            row["quantity"] = task.quantity;
        } else if (task.category == "Sign") {
            const auto &tile = *w.tile(task.at);
            const auto &face = tile.at(task.index ? "back_text" : "front_text");
            showNote = face.at("messages").element == 10;
            row["side"] = task.index ? "back" : "front";
            if (tile.value("is_waxed"))
                row["waxed"] = true;
            if (face.value("has_glowing_text"))
                row["glowing"] = true;
            row["color"] = face.text("color").left(32);
            Array lines;
            for (const auto &line : face.at("messages").list) {
                if (lines.size() == 4) {
                    row["truncated"] = true;
                    break;
                }
                auto text = line.type == 8 ? line.str : line.text("text");
                if (text.size() > 128)
                    row["truncated"] = true;
                lines.append(text.left(128));
            }
            row["lines"] = lines;
        } else if (task.quantity != 1)
            row["quantity"] = task.quantity;
        if (showNote) {
            row["note"] = task.instruction.left(512);
            if (task.instruction.size() > 512)
                row["truncated"] = true;
        }
        rows.append(row);
    }
    Object result{{"scope", bounds(area)}, {"details", rows}};
    page(result, tasks.size(), start, rows.size());
    return result;
}
Object copyInfo(const World &w, const Object &args) {
    auto value = args["part"].toString();
    if (value.isEmpty())
        fail("Give a source part name or UID to list copies.");
    const auto &part = w.parts.at(partIndex(w, value));
    std::optional<PartChanges> differences;
    if (args["verify"].toBool())
        differences = compareCopies(w, part);
    Array entries;
    int offset = args["offset"].toInt(), limit = args["limit"].toInt(16);
    for (int i = offset; i < part.copies.size() && entries.size() < limit; ++i) {
        int o = part.orientations.value(i);
        Object item{{"index", i}, {"area", bounds(part.occurrence(i))}};
        if (differences)
            item["pending_updates"] = differences->perCopy.at(i);
        if (o & 4)
            item["mirror"] = "x";
        if (o & 3)
            item["turns"] = o & 3;
        auto exclusions = part.overrides.value(i);
        if (!exclusions.isEmpty()) {
            Array boxes;
            for (auto box : exclusions.mid(0, 16))
                boxes.append(bounds(Box(part.copies.at(i) + box.lo, part.copies.at(i) + box.hi)));
            item["exceptions"] = boxes;
            item["exception_count"] = exclusions.size();
        }
        entries.append(item);
    }
    Object result{{"part", part.name}, {"source", bounds(part.source)}, {"copies", entries}};
    if (part.pivotTwice) {
        Array pivot;
        for (int axis = 0; axis < 3; ++axis)
            pivot.append(part.source.lo[axis] + part.pivot()[axis] * .5);
        result["pivot"] = pivot;
    }
    if (differences) {
        Array sample;
        for (auto p : differences->sample.mid(0, 16))
            sample.append(point(p));
        int exceptions = 0;
        for (const auto &boxes : part.overrides)
            exceptions += boxes.size();
        result["exception_count"] = exceptions;
        result["pending_updates"] = differences->total();
        result["update_sample"] = sample;
    }
    page(result, part.copies.size(), offset, entries.size());
    return result;
}

struct Transitions {
    explicit Transitions(int limit) : limit(limit) {}
    int limit;
    QMap<quint32, int> counts;
    bool truncated = false;
    void add(Id before, Id after) {
        quint32 key = (quint32(before) << 16) | after;
        if (counts.size() < limit || counts.contains(key))
            ++counts[key];
        else
            truncated = true;
    }
    void append(Object &result) const {
        Array entries;
        for (auto [key, count] : counts.asKeyValueRange())
            entries.append(
                Object{{"before", shortId(Id(key >> 16))}, {"after", shortId(Id(key))}, {"count", count}});
        result["transitions"] = entries;
        if (truncated)
            result["transitions_truncated"] = true;
    }
};

Object changeInfo(const Preview &draft, Box area, const Object &args) {
    const auto offset = args["offset"].toInt(), limit = args["limit"].toInt(16);
    Array cells;
    Transitions transitions(args["transition_limit"].toInt(16));
    int total = 0, dataOnly = 0;
    for (const auto &diff : draft.sections) {
        const Pos start = diff.key * 16;
        if (!diff.count || !area.intersects(Box(start, start + 15)))
            continue;
        for (int i = 0; i < 4096; ++i) {
            if (!diff.mask.testBit(i))
                continue;
            const auto p = start + local(i);
            if (!area.has(p))
                continue;
            const auto before = draft.baseline.get(p), after = draft.model.get(p);
            transitions.add(before, after);
            if (before == after)
                ++dataOnly;
            if (total++ >= offset && cells.size() < limit) {
                Object cell{{"at", point(p)}, {"before", shortId(before)}, {"after", shortId(after)}};
                if (before == after)
                    cell["data_only"] = true;
                cells.append(cell);
            }
        }
    }
    Object result{{"scope", bounds(area)}, {"layer", "design"}, {"cells", cells}};
    if (dataOnly)
        result["data_only"] = dataOnly;
    transitions.append(result);
    page(result, total, offset, cells.size());
    return result;
}

struct Reader {
    const World &w;
    SurveyRef site;
    bool designOnly;
    Id get(Pos p) const { return designOnly ? w.get(p) : siteBlock(w, site.get(), p); }
    Object cell(Pos p, bool withLink = false) const {
        auto id = get(p);
        bool terrain = id && !w.get(p);
        Object result{{"at", point(p)},
                      {"state", shortId(id)},
                      {"source", terrain              ? "survey"
                                 : id                 ? "design"
                                 : w.intent.clears(p) ? "clear"
                                                      : "empty"}};
        if (isProtected(site.get(), p))
            result["protected"] = true;
        if ((terrain ? site->terrain : w).tile(p))
            result["block_data"] = true;
        if (site && site->terrain.get(p) && !terrain)
            result["underlying_survey"] = shortId(site->terrain.get(p));
        if (withLink)
            for (const auto &part : w.parts) {
                if (part.copies.isEmpty())
                    continue;
                for (int i = -1; i < part.copies.size(); ++i) {
                    auto box = part.occurrence(i);
                    if (!box.has(p))
                        continue;
                    Object link{{"part", part.name}, {"source_at", point(p)}};
                    if (i >= 0) {
                        // Reflections invert themselves. Only a pure quarter
                        // turn needs its direction reversed.
                        const int o = part.orientations.value(i);
                        const int inverse = (o & 4) ? o : ((4 - o) & 3);
                        auto local = p - box.lo;
                        link["copy_index"] = i;
                        const auto source = part.source.lo + orientedLocal(local, box.size(), inverse);
                        link["source_at"] = point(source);
                        if (o || w.get(source) != id)
                            link["source_state"] = shortId(w.get(source));
                        if (o & 4)
                            link["mirror"] = "x";
                        if (o & 3)
                            link["turns"] = o & 3;
                        for (auto region : part.overrides.value(i))
                            if (region.has(local))
                                link["exception"] = true;
                    }
                    result["link"] = link;
                    return result; // Linked regions cannot overlap.
                }
            }
        return result;
    }
    Object map(Box area) const {
        if (!area.valid() || glm::any(glm::greaterThan(area.size(), Pos(128))) || area.volume() > 16384)
            fail("Map at most 16,384 cells and 128 per axis. Give a smaller area, one y level, a block "
                 "filter or points.");
        Array layers, palette, terrain, data, protectedAreas;
        QString cleared;
        int occupied = 0;
        QHash<quint32, int> codes;
        // A state from the survey gets a separate index even if it is also in the design.
        for (int y = area.lo.y; y <= area.hi.y; ++y) {
            Array rows;
            for (int z = area.lo.z; z <= area.hi.z; ++z) {
                QString row;
                for (int x = area.lo.x; x <= area.hi.x; ++x) {
                    const Pos p{x, y, z};
                    auto id = get(p);
                    if (!id) {
                        row += '.';
                        if (w.intent.clears(p))
                            cleared += '1';
                        else
                            cleared += '0';
                        continue;
                    }
                    ++occupied;
                    cleared += '0';
                    bool survey = !w.get(p);
                    quint32 key = id + (survey ? 65536 : 0);
                    if (!codes.contains(key)) {
                        if (codes.size() >= symbols.size())
                            fail("Map fewer than 63 distinct states. Reduce the region or request points.");
                        if (survey)
                            terrain.append(QString(symbols.at(palette.size())));
                        codes[key] = palette.size();
                        palette.append(shortId(id));
                    }
                    row += symbols.at(codes.value(key));
                    if ((survey ? site->terrain : w).tile(p) && data.size() < 32)
                        data.append(point(p));
                }
                rows.append(row);
            }
            layers.append(rows);
        }
        Object result{{"origin", point(area.lo)},
                      {"dimensions", point(area.size())},
                      {"occupied", occupied},
                      {"palette", palette},
                      {"layers", layers},
                      {"key", symbols.left(palette.size())},
                      {"order", "layers +Y, rows +Z, columns +X, . empty"}};
        if (!terrain.isEmpty())
            result["survey_keys"] = terrain;
        if (!data.isEmpty())
            result["block_data_sample"] = data;
        if (cleared.contains('1'))
            result["clear_mask_yzx"] = cleared;
        if (site) {
            for (auto box : site->protectedAreas)
                if (area.intersects(box))
                    protectedAreas.append(bounds(box));
            if (!protectedAreas.isEmpty())
                result["protected"] = protectedAreas;
        }
        return result;
    }
    Object find(Box area, const Object &args) const {
        BlockFilter filter(args["block"].toString().trimmed());
        if (filter.id == "minecraft:air")
            fail("Use a map or points to inspect empty cells.");
        int offset = args["offset"].toInt(), limit = args["limit"].toInt(16);
        qint64 count = 0;
        Array cells;
        // Sort section keys before paging so distant, sparse sites have a stable order
        // without materializing every matching block or scanning the empty volume.
        auto search = [&](const World &layer, bool survey) {
            std::vector<Pos> keys;
            for (const auto &[key, chunk] : layer.chunks)
                if (area.intersects(Box(key * 16, key * 16 + 15)))
                    keys.push_back(key);
            std::ranges::sort(keys,
                              [](Pos a, Pos b) { return std::tie(a.y, a.z, a.x) < std::tie(b.y, b.z, b.x); });
            for (auto key : keys) {
                const auto &chunk = layer.chunks.at(key);
                for (int i = 0; i < 4096; ++i) {
                    auto id = chunk->cells[i];
                    if (!id || !filter.matches(id))
                        continue;
                    const Pos p = key * 16 + local(i);
                    if (!area.has(p) || (survey && (w.get(p) || w.intent.clears(p))))
                        continue;
                    if (count++ >= offset && cells.size() < limit)
                        cells.append(cell(p));
                }
            }
        };
        search(w, false);
        if (!designOnly && site)
            search(site->terrain, true);
        Object result{{"scope", bounds(area)}, {"cells", cells}};
        page(result, count, offset, cells.size());
        return result;
    }
};
} // namespace

Object designDiff(const World &from, const World &to) {
    Transitions transitions(64);
    Box extent;
    qint64 dataOnly = 0;
    auto diff = compareDesigns(from, to, [&](Pos p) {
        extent.add(p);
        auto a = from.get(p), b = to.get(p);
        if (a && b && (a == b || ((from.tile(p) || to.tile(p)) && resolvedState(a) == resolvedState(b))))
            ++dataOnly;
        if (a || b) // Clear instructions are counted separately.
            transitions.add(a, b);
    });
    // Replaying a plan can allocate fresh internal IDs. Compare layout,
    // orientations, pivots, copy exceptions and names independently of IDs.
    bool layout = from.parts.size() != to.parts.size(), ids = layout;
    if (diff.parts && !layout)
        for (int i = 0; i < from.parts.size(); ++i) {
            auto a = from.parts.at(i);
            const auto &b = to.parts.at(i);
            ids |= a.uid != b.uid || a.copyIds != b.copyIds;
            a.uid = b.uid;
            a.copyIds = b.copyIds;
            layout |= a != b;
        }
    const bool metadata = from.title != to.title || from.author != to.author ||
                          from.description != to.description || from.dataVersion != to.dataVersion ||
                          from.extensions != to.extensions || from.intent != to.intent;
    Object result{{"before_blocks", from.count},
                  {"after_blocks", to.count},
                  {"added", diff.added},
                  {"removed", diff.removed},
                  {"replaced", diff.updated},
                  {"changedIntent", diff.changedIntent},
                  {"objectsChanged", diff.objects},
                  {"partsChanged", layout},
                  {"partIdsChanged", ids},
                  {"metadataChanged", metadata},
                  {"same_design", !extent.valid() && !layout && !diff.objects}};
    if (dataOnly)
        result["data_only"] = dataOnly;
    if (extent.valid()) {
        result["extent"] = bounds(extent);
        Array samples;
        for (auto p : diff.samples.mid(0, 8))
            samples.append(point(p));
        result["samples"] = samples;
    }
    transitions.append(result);
    return result;
}

QJsonObject readRegion(const World &w, Box area, const Object &args, const Preview *draft) {
    Reader reader{w, siteContext(w), args["design_only"].toBool()};
    if (args.contains("transition_limit") && !args["changes"].toBool())
        fail("Use transition_limit with changes=true.");
    if (args.contains("verify") && !args["copies"].toBool())
        fail("Use verify with a part and copies=true.");
    if (args["details"].toBool())
        for (auto k : {"points", "copies", "block", "changes", "design_only"})
            if (args.contains(k))
                fail("Use details with an optional region, level and paging.");
    if (args["changes"].toBool()) {
        if (!draft)
            fail("Use changes=true with a proposal_id or --draft.");
        for (auto key : {"points", "copies", "block", "design_only"})
            if (args.contains(key))
                fail("Use changes with an optional region, level and paging.");
    }
    if (args.contains("points")) {
        for (auto k : {"area", "part", "y", "copies", "block", "limit", "offset"})
            if (args.contains(k))
                fail("Use points without a region, search filter or paging.");
        Array cells;
        for (auto p : args["points"].toArray())
            cells.append(reader.cell(position(p), true));
        return {{"cells", cells}};
    }
    if (args["copies"].toBool()) {
        for (auto k : {"y", "block", "design_only"})
            if (args.contains(k))
                fail("List copies by part without a level or block filter.");
        return copyInfo(w, args);
    }
    if (args.contains("y")) {
        int y = args["y"].toInt();
        if ((args.contains("area") || args.contains("part")) && (y < area.lo.y || y > area.hi.y))
            fail("The chosen Y level is outside the region.");
        area.lo.y = area.hi.y = y;
    }
    if (args["changes"].toBool())
        return changeInfo(*draft, area, args);
    if (args["details"].toBool())
        return detailInfo(w, area, args);
    if (args.contains("block"))
        return reader.find(area, args);
    if (args.contains("offset") || args.contains("limit"))
        fail("Paging requires a block search, copies, details or draft changes.");
    return reader.map(area);
}

Object lookupBlocks(const Object &args) {
    if (args.contains("queries")) {
        if (args.contains("query"))
            fail("Use either query or queries.");
        Array results;
        auto item = args;
        item.remove("queries");
        for (auto v : args["queries"].toArray()) {
            item["query"] = v;
            results.append(lookupBlocks(item));
        }
        return {{"results", results}};
    }
    auto query = args["query"].toString().simplified().toLower();
    if (query.startsWith("minecraft:"))
        query.remove(0, 10);
    if (query.isEmpty())
        fail("Enter a block ID or search terms such as oak stairs.");
    const auto words = query.split(' ', Qt::SkipEmptyParts);
    const auto candidate = words.join('_');
    auto exact = candidate.section('[', 0, 0);
    Array found;
    if (blockRegistry().contains(exact) || exact == "air") {
        Object result{{"id", exact},
                      {"draw", drawable(exact)},
                      {"material", buildingMaterial(exact)},
                      {"states", blockRegistry().value(exact).toObject()}};
        if (candidate.contains('[')) {
            try {
                result["state"] = validatedState(candidate).mid(10);
                result["valid_state"] = true;
            } catch (const std::runtime_error &error) {
                result["valid_state"] = false;
                result["error"] = QString::fromUtf8(error.what());
            }
        }
        if (buildingMaterial(exact)) {
            result["shape"] = shapeClass(exact);
            result["solid_top"] = supportsFace(block(exact), dirs[2]);
        }
        return result;
    }
    int start = args["offset"].toInt(), limit = args["limit"].toInt(16), total = 0;
    for (const auto &id : blockRegistry().keys()) {
        if (!std::ranges::all_of(words, [&](const QString &word) { return id.contains(word); }))
            continue;
        if (total++ >= start && found.size() < limit)
            found.append(id);
    }
    Object result{{"matches", found}};
    page(result, total, start, found.size());
    return result;
}

Object projectSummary(const World &w) {
    Object data{{"title", w.title.left(200)},
                {"blocks", w.count},
                {"bounds", bounds(visibleBounds(w))},
                {"selection", w.selection ? QJsonValue(bounds(*w.selection)) : QJsonValue::Null}};
    Array parts;
    for (auto &part : w.parts) {
        if (parts.size() >= 32)
            break;
        Object p{{"name", part.name}, {"area", bounds(part.source)}};
        if (!part.copies.isEmpty())
            p["copies"] = part.copies.size();
        parts.append(p);
    }
    data["parts"] = parts;
    if (!w.entities.list.empty())
        data["objects"] = qint64(w.entities.list.size());
    if (w.parts.size() > parts.size())
        data["part_count"] = w.parts.size();
    if (auto site = siteContext(w)) {
        data["survey"] = true;
        Array regions;
        for (auto box : site->protectedAreas)
            regions.append(bounds(box));
        data["protected"] = regions;
    }
    auto district = districtContext(w);
    if (!district.isEmpty()) {
        data["district"] = district["district"];
        Array routes;
        for (auto r : district["routes"].toArray())
            routes.append(r.toObject()["name"]);
        data["route_names"] = routes;
    }
    return data;
}
} // namespace assist
