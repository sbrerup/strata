#include "assist.h"
#include "assistgen.h"
#include "assistops.h"
#include "assistschema.h"
#include "architecture.h"
#include "details.h"
#include "district.h"
#include "metadata.h"
#include "parts.h"
#include "placement.h"
#include "planning.h"
#include "revisions.h"
#include "site.h"

namespace assist {
namespace {
using Object = QJsonObject;
using Array = QJsonArray;
const QStringList memoryFields{"style", "palette", "brief", "decisions"};
int integer(QJsonValue v, int lo, int hi, QString key) {
    auto n = v.toInt(lo - 1);
    if (!v.isDouble() || n < lo || n > hi)
        fail(QString("Use an integer from %1 to %2 for %3.").arg(lo).arg(hi).arg(key));
    return n;
}
void fields(const Object &o, const QStringList &names) {
    for (auto k : o.keys())
        if (!names.contains(k))
            fail("Unknown proposal field: " + k.left(64));
}
QString text(const Object &o, QString key, int limit = 120) {
    auto value = o.value(key);
    if (!value.isString() || value.toString().size() > limit || value.toString().trimmed().isEmpty())
        fail("Give a valid " + key + " of up to " + QString::number(limit) + " characters.");
    return value.toString().trimmed();
}
Object prices(const World &w) {
    Object result;
    auto stored = w.extensions.value("UnitPrices");
    for (const auto &[id, v] : stored.fields)
        if (v.type == 6 && v.asDouble() >= 0 && v.asDouble() <= 1e6)
            result[id] = v.asDouble();
    return result;
}
Object counts(const Quantities &q) {
    Object result;
    for (auto [k, n] : q.asKeyValueRange())
        result[k] = n;
    return result;
}
double cost(const Quantities &items, const Object &p) {
    double sum = 0;
    for (auto [k, n] : items.asKeyValueRange())
        sum += n * p.value(k).toDouble(1);
    return sum;
}
Object replace(World &w, Box area, const Object &step) {
    BlockFilter filter(text(step, "from"));
    auto from = material(filter.id), to = material(text(step, "to"));
    if (from == to || shapeClass(from) != shapeClass(to))
        fail("Use different materials with matching shapes, such as spruce stairs and oak stairs.");
    bool linked = step.value("linked").toBool();
    int index = editSource(w, area, step);
    if (linked && (index < 0 || w.parts.at(index).copies.isEmpty()))
        fail("Select a linked source in Parts to include copies.");
    Id target = block(to);
    const auto source = state(from, filter.required);
    Object result{{"from", source}, {"to", to}};
    QList<Pos> points;
    w.visit(area, [&](Pos p, Id id) {
        if (filter.matches(id))
            points.append(p);
    });
    if (points.isEmpty())
        fail("No " + source + " in the chosen region.");
    int updated = 0, skipped = 0;
    for (auto p : points) {
        auto old = w.get(p);
        if (w.tile(p))
            fail("This replacement would remove block data at " + coords(p, ", "));
        const auto replacement = replaceState(old, target);
        w.put(p, replacement);
        if (!linked)
            continue;
        // Propagate only the requested material change. Never apply unrelated pending
        // changes from the source, or overwrite hand edits at a destination.
        const auto &part = w.parts.at(index);
        for (int i = 0; i < part.copies.size(); ++i) {
            auto orientation = part.orientations.value(i);
            Pos local = orientedLocal(p - area.lo, area.size(), orientation);
            Pos q = part.copies.at(i) + local;
            if (std::ranges::any_of(part.overrides.value(i), [&](Box b) { return b.has(local); }) ||
                w.tile(q) ||
                !matchesCopyState(resolvedState(w.get(q)), resolvedState(orientedState(old, orientation)))) {
                ++skipped;
                continue;
            }
            // Replace first, then orient, as the Parts inspector does. Doing
            // these in the opposite order loses explicit default properties
            // (e.g. west turned to north) and leaves copies marked dirty.
            w.put(q, orientedState(replacement, orientation));
            ++updated;
        }
    }
    result["source"] = points.size();
    result["linked"] = updated;
    result["skipped"] = skipped;
    return result;
}
Object reduceItems(World &w, Box area, int percent) {
    if (area.volume() > 2000000)
        fail("Choose a region under two million cells to hollow.");
    for (const auto &part : w.parts)
        if (!part.copies.isEmpty())
            for (int i = -1; i < part.copies.size(); ++i)
                if (part.occurrence(i).intersects(area))
                    fail("Exclude linked parts before hollowing a solid.");
    // Work from an immutable occupancy map. Every cavity must stay behind a shell
    // of full, opaque building blocks, away from attachments and survey changes.
    auto site = siteContext(w);
    QHash<Id, bool> safe;
    auto solid = [&](Pos p) {
        if (!area.has(p) || w.tile(p) || (site && (isProtected(site.get(), p) || site->terrain.get(p))) ||
            w.intent.clears(p))
            return false;
        Id id = w.get(p);
        if (!id)
            return false;
        if (!safe.contains(id)) {
            auto k = base(nameOf(id));
            bool ok = false;
            try {
                material(k);
                ok = shapeClass(k) == "solid" && !k.contains("glass") && !k.contains("lantern") &&
                     !k.contains("glowstone") && stateOptions(id).isEmpty() && solidSupport(id);
            } catch (const std::exception &) {
            }
            safe[id] = ok;
        }
        return safe.value(id);
    };
    auto items = planMaterials(w, area).inventory;
    qint64 before = 0;
    for (auto count : items)
        before += count;
    auto target = (before * percent + 99) / 100;
    QList<Pos> remove;
    area.each([&](Pos p) {
        if (remove.size() >= target || !solid(p))
            return;
        for (auto delta : dirs)
            if (!solid(p + delta))
                return;
        remove.append(p);
    });
    if (remove.isEmpty())
        fail("No fully enclosed structural blocks can be removed here.");
    for (auto p : remove)
        w.put(p, 0);
    return {{"metric", "items"},
            {"targetPercent", percent},
            {"targetMet", remove.size() >= target},
            {"beforeItems", before},
            {"afterItems", before - remove.size()},
            {"savingsPercent", 100. * remove.size() / before}};
}
Object optimize(World &w, Box area, Object step) {
    int percent = step.contains("percent") ? integer(step["percent"], 1, 90, "percent") : 25;
    if (step.value("metric") == "items") {
        if (step.contains("from") || step.contains("to") || step.value("linked").toBool())
            fail("Item reduction only hollows unlinked solids. Use cost for substitutions.");
        return reduceItems(w, area, percent);
    }
    if (step.contains("metric") && step.value("metric") != "cost")
        fail("Use cost or items for the optimization metric.");
    auto p = prices(w);
    if (p.isEmpty())
        fail("Set item prices in Project notes first.");
    auto before = planMaterials(w, area);
    auto start = cost(before.inventory, p);
    if (start <= 0)
        fail("The selected area has no material cost to reduce.");
    QStringList options = p.keys();
    options.append({"minecraft:stone", "minecraft:oak_planks", "minecraft:oak_stairs", "minecraft:oak_slab",
                    "minecraft:oak_log", "minecraft:oak_fence", "minecraft:cobblestone_wall"});
    if (step.contains("to"))
        options = {material(step["to"].toString())};
    QString from, to;
    double best = 0;
    for (auto [id, n] : before.inventory.asKeyValueRange()) {
        if (!before.blocks.contains(id))
            continue;
        if (step.contains("from") && id != material(step["from"].toString()))
            continue;
        try {
            material(id);
        } catch (const std::exception &) {
            continue;
        }
        for (auto candidate : options) {
            if (shapeClass(id) != shapeClass(candidate) || id == candidate)
                continue;
            double saving = (p.value(id).toDouble(1) - p.value(candidate).toDouble(1)) * n;
            if (saving <= best)
                continue;
            try {
                material(candidate);
            } catch (const std::exception &) {
                continue;
            }
            best = saving;
            from = id;
            to = candidate;
        }
    }
    if (!best)
        fail("No cheaper compatible material found with these prices.");
    step["from"] = from;
    step["to"] = to;
    auto result = replace(w, area, step);
    result["metric"] = "cost";
    auto after = cost(planMaterials(w, area).inventory, p);
    result["beforeCost"] = start;
    result["afterCost"] = after;
    result["savingsPercent"] = 100 * (start - after) / start;
    result["targetPercent"] = percent;
    result["targetMet"] = after <= start * (1 - percent / 100.);
    return result;
}
Object issues(const World &w, Box area, bool standalone = false) {
    auto site = siteContext(w);
    auto checks = checkBuild(w, area, false, standalone ? CheckScope::Standalone : CheckScope::Contextual,
                             [&](Pos p) { return siteBlock(w, site.get(), p); });
    Array list;
    for (auto &issue : checks.issues.mid(0, 32))
        list.append(
            Object{{"position", point(issue.pos)}, {"reason", issue.reason}, {"block", nameOf(issue.id)}});
    return {{"checked", checks.checked}, {"issues", checks.count}, {"findings", list}};
}
Box scope(const World &w, const Object &s, const std::optional<Box> &selection) {
    if (s["op"] == "pattern" || s["op"] == "detail" || (s["op"] == "draw" && s.contains("points")) ||
        (s["op"] == "route" && s.contains("name")))
        return {};
    if (s.contains("area"))
        return readBox(s.value("area"));
    if (s.contains("part"))
        return partArea(w, text(s, "part"));
    if (s["op"] == "district")
        return visibleBounds(w);
    if (selection)
        return *selection;
    if (s["op"] == "generate" && !visibleBounds(w).valid())
        return Box({}, generationSizes.value(s["kind"].toString()).standard - 1);
    if (s["op"] == "check" || s["op"] == "route")
        return visibleBounds(w);
    fail("Select a region, provide bounds or choose a named part.");
}
} // namespace

Box visibleBounds(const World &w) {
    auto b = deliveryBounds(w);
    if (auto site = siteContext(w)) {
        auto terrain = site->terrain.bounds();
        if (terrain.valid()) {
            b.add(terrain.lo);
            b.add(terrain.hi);
        }
    }
    return b;
}
Pos position(QJsonValue v) {
    auto a = v.toArray();
    if (a.size() != 3)
        fail("Use three coordinates [x, y, z].");
    Pos p;
    for (int i = 0; i < 3; i++)
        p[i] = integer(a[i], -30000000, 30000000, "each coordinate");
    return p;
}
QJsonArray point(Pos p) {
    return {p.x, p.y, p.z};
}
QJsonArray bounds(Box b) {
    return b.valid() ? Array{point(b.lo), point(b.hi)} : Array{};
}
Box readBox(QJsonValue value) {
    auto a = value.toArray();
    if (a.size() != 2)
        fail("Use two corners for the area.");
    return {position(a.at(0)), position(a.at(1))};
}
int partIndex(const World &w, const QString &key) {
    const auto name = key.trimmed();
    for (int i = 0; i < w.parts.size(); ++i)
        if (w.parts.at(i).uid == name)
            return i;
    for (int i = 0; i < w.parts.size(); ++i)
        if (!w.parts.at(i).name.compare(name, Qt::CaseInsensitive))
            return i;
    QStringList names;
    for (const auto &part : w.parts)
        if (names.size() < 6 || part.name.contains(name, Qt::CaseInsensitive))
            names << part.name;
    fail("No part named " + name.left(80) + "." +
         (names.isEmpty() ? " Give an explicit area."
                          : " Available parts include " + names.mid(0, 8).join(", ") + "."));
}
Box partArea(const World &w, const QString &name) {
    return w.parts.at(partIndex(w, name)).source;
}
int editSource(const World &w, Box area, const Object &step) {
    // Named selections can share the footprint of a linked component. Only
    // one linked source can own it, and an explicit part must take precedence.
    if (step.contains("part"))
        return partIndex(w, step["part"].toString());
    for (int i = 0; i < w.parts.size(); ++i)
        if (w.parts.at(i).source == area && !w.parts.at(i).copies.empty())
            return i;
    return sourcePart(w, area);
}
Object memory(const World &w) {
    Object result;
    auto data = w.extensions.value("Assist");
    for (auto k : memoryFields)
        result[k] = data.text(k).left(2048);
    return result;
}
void setMemory(World &w, const Object &values) {
    fields(values, memoryFields);
    Tag data;
    for (auto k : values.keys()) {
        auto value = values.value(k);
        if (!value.isString() || value.toString().size() > 2048)
            fail("Each project note can contain up to 2,048 characters.");
        auto s = value.toString().trimmed();
        if (k == "palette")
            for (auto id : s.split(',', Qt::SkipEmptyParts))
                material(id.trimmed());
        if (!s.isEmpty())
            data[k] = s;
    }
    if (data.fields.empty())
        w.extensions.remove("Assist");
    else
        w.extensions["Assist"] = data;
}
Object inspect(const World &w, Box area, int sampleLimit, bool includeSurvey) {
    QHash<Id, qint64> ids;
    Array samples;
    auto site = siteContext(w);
    qint64 n = 0;
    auto collect = [&](Pos p, Id id) {
        ids[id]++;
        ++n;
        if (samples.size() < sampleLimit)
            samples.append(Object{{"at", point(p)}, {"state", nameOf(id)}});
    };
    if (area.valid()) {
        w.visit(area, collect);
        if (includeSurvey && site)
            site->terrain.visit(area, [&](Pos p, Id id) {
                if (!w.get(p) && !w.intent.clears(p))
                    collect(p, id);
            });
    }
    auto materials = planMaterials(ids);
    return {{"scope", bounds(area)},
            {"dimensions", point(area.size())},
            {"materials", counts(materials.blocks)},
            {"occupied", n},
            {"samples", samples},
            {"inventory", counts(materials.inventory)}};
}
Object context(const World &w, std::optional<Box> materialScope) {
    auto visible = visibleBounds(w);
    auto info = inspect(w, materialScope.value_or(w.selection.value_or(visible)), 0);
    info.remove("samples");
    Array parts, protectedAreas;
    for (auto &part : w.parts)
        parts.append(Object{{"uid", part.uid},
                            {"name", part.name},
                            {"area", bounds(part.source)},
                            {"copies", part.copies.size()},
                            {"exceptions", part.overrides.size()}});
    if (auto site = siteContext(w))
        for (auto b : site->protectedAreas)
            protectedAreas.append(bounds(b));
    info["title"] = w.title.left(200);
    info["blocks"] = w.count;
    info["bounds"] = bounds(visible);
    info["selection"] = w.selection ? QJsonValue(bounds(*w.selection)) : QJsonValue::Null;
    info["parts"] = parts;
    info["protected"] = protectedAreas;
    info["prices"] = prices(w);
    info["memory"] = memory(w);
    const auto district = districtContext(w);
    for (auto [k, v] : district.asKeyValueRange())
        info[k.toString()] = v;
    return info;
}

Object check(const World &w, Box area, bool standalone, bool summary) {
    auto result = issues(w, area, standalone);
    if (summary)
        return result;
    auto report = inspect(w, area, 0, !standalone);
    result["materials"] = report["materials"];
    result["inventory"] = report["inventory"];
    return result;
}

Object route(const World &w, Box &area, const Object &step, WalkRoute &walk) {
    auto endpoints = step;
    if (step.contains("name")) {
        const auto name = step["name"].toString().trimmed();
        auto routes = districtContext(w)["routes"].toArray();
        auto entry = std::find_if(routes.constBegin(), routes.constEnd(), [&](auto v) {
            return v.toObject()["name"].toString().compare(name, Qt::CaseInsensitive) == 0;
        });
        if (entry == routes.constEnd())
            fail("Unknown route " + name.left(80) + ". Inspect saved routes or give start and finish.");
        endpoints = entry->toObject();
        area = readBox(endpoints["area"]);
    }
    auto site = siteContext(w);
    walk =
        traceRoute([&](Pos p) { return siteBlock(w, site.get(), p); }, area, position(endpoints["start"]),
                   position(endpoints["finish"]), {step["doors"].toBool(true), step["ladders"].toBool(true)});
    Object result{{"reachable", walk.length >= 0}, {"start", endpoints["start"]},
                  {"finish", endpoints["finish"]}, {"horizontal", walk.length},
                  {"vertical", walk.vertical},     {"uncertain", walk.uncertain.size()},
                  {"reason", walk.reason}};
    if (endpoints.contains("name"))
        result["name"] = endpoints["name"];
    if (walk.obstacle) {
        result["obstacle"] = point(*walk.obstacle);
        result["protected"] = isProtected(site.get(), *walk.obstacle);
        result["obstacle_block"] = nameOf(siteBlock(w, site.get(), *walk.obstacle));
    }
    return result;
}

QByteArray utf8(const QByteArray &file) {
    const auto encoding = QStringConverter::encodingForData(file);
    return encoding ? QString(QStringDecoder(*encoding)(file)).toUtf8() : file;
}

Preview preview(const World &source, const Object &plan) {
    if (source.active)
        fail("Finish the current edit before asking Assist.");
    fields(plan, {"title", "steps"});
    if (plan.contains("title"))
        text(plan, "title", 256);
    const auto steps = plan["steps"].toArray();
    if (steps.isEmpty() || steps.size() > 12)
        fail("A proposal must contain 1–12 steps.");
    Preview out;
    out.baseline = metadata::snapshot(source);
    out.model = metadata::snapshot(source);
    out.selection = out.model.selection = source.selection;
    out.serial = source.serial;
    out.revision = source.revision;
    out.plan = plan;
    auto reusable = steps;
    auto &w = out.model;
    w.begin("Assist preview");
    Array milestones;
    Box inspectionArea;
    Map<Tag> reviewedDetails;
    for (const auto &value : steps) {
        const auto step = value.toObject();
        try {
            schema::validateStep(step);
            auto op = step["op"].toString();
            if (op != "replace")
                for (auto k : {"material", "trim", "from", "to"})
                    if (step.contains(k))
                        material(text(step, k));
            if (op != "route" && op != "check")
                out.routes.clear(); // Never overlay an intermediate route on later geometry.
            auto selection = source.selection;
            if (!selection && op != "generate")
                selection = w.selection;
            if (op == "check" && inspectionArea.valid())
                selection = inspectionArea;
            auto area = scope(w, step, selection);
            // A desktop or MCP selection is transient. Preserve its exact target
            // in a shared plan, leaving step-to-step dependencies dynamic.
            if (source.selection && area.valid() && !step.contains("part") && !step.contains("area") &&
                op != "district" && !(op == "check" && inspectionArea.valid())) {
                auto pinned = step;
                pinned["area"] = bounds(area);
                reusable[milestones.size()] = pinned;
            }
            Object result;
            if (op == "generate") {
                auto kind = step["kind"].toString();
                if (area.size().y == 1 && kind != "roof" && kind != "floor")
                    area.hi.y += generationSizes.value(kind).standard.y - 1;
                if (!legal(area.hi) || glm::any(glm::greaterThan(area.size(), Pos(128))))
                    fail("Use a generation region of at most 128 blocks per axis.");
                auto firstPart = w.parts.size();
                generate(w, area, step);
                if (kind == "floor")
                    area.hi.y = area.lo.y;
                if (kind == "roof")
                    area.add(w.parts.at(firstPart).source.hi);
                w.selection = area;
                result["part"] = w.parts.at(firstPart).name;
                result["kind"] = kind;
                result["variant"] = step["variant"].toInt();
            } else if (op == "replace" || op == "optimize") {
                result = op == "replace" ? replace(w, area, step) : optimize(w, area, step);
                w.selection = area;
            } else if (op == "resize") {
                Dimensions d;
                d.area = area;
                d.axis = QStringList{"x", "y", "z"}.indexOf(text(step, "axis"));
                d.length = integer(step["length"], 1, 8192, "length");
                int mode = QStringList{"repeat", "stretch", "roof"}.indexOf(
                    step.contains("mode") ? text(step, "mode") : "stretch");
                if (mode < 0 || d.axis < 0)
                    fail("Choose a resize axis and a supported mode.");
                d.mode = ResizeMode(mode);
                if (step.contains("fixedStart"))
                    d.fixedStart = integer(step["fixedStart"], 0, 8192, "fixedStart");
                if (step.contains("fixedEnd"))
                    d.fixedEnd = integer(step["fixedEnd"], 0, 8192, "fixedEnd");
                if (step.contains("bay"))
                    d.bay = integer(step["bay"], 1, 8192, "bay");
                d.centerLinked = step["centerLinked"].toBool(true);
                auto resize = resizeDesign(w, d);
                adoptGeometry(w, resize.model);
                w.selection = resize.area;
                result["after"] = bounds(resize.area);
                result["preserved"] = resize.preserved;
                result["links"] = Array::fromStringList(resize.links);
            } else if (op == "district") {
                result = reviseDistrict(w, step);
            } else if (op == "detail") {
                result = editDetail(w, source, reviewedDetails, area, step);
            } else if (op == "check") {
                result = check(w, area, step["standalone"].toBool());
            } else if (op == "route") {
                WalkRoute walk;
                result = route(w, area, step, walk);
                out.routes << std::move(walk);
            } else {
                result = nativeEdit(w, area, step);
            }
            const int sourceIndex = schema::canIncludeCopies(step) ? editSource(w, area, step) : -1;
            out.linkedCopies.append(sourceIndex >= 0 ? w.parts.at(sourceIndex).copies.size() : 0);
            if (op != "route" && op != "check") {
                if (step["linked"].toBool() && sourceIndex >= 0) {
                    const auto &part = w.parts.at(sourceIndex);
                    for (int i = 0; i < part.copies.size(); i++) {
                        inspectionArea.add(part.occurrence(i).lo);
                        inspectionArea.add(part.occurrence(i).hi);
                    }
                }
                inspectionArea.add(area.lo);
                inspectionArea.add(area.hi);
                if (w.selection) {
                    inspectionArea.add(w.selection->lo);
                    inspectionArea.add(w.selection->hi);
                }
            }
            result["area"] = bounds(area);
            result["op"] = op;
            result["label"] = step.value("label").toString(op);
            milestones.append(result);
        } catch (const std::runtime_error &error) {
            fail(QString("Step %1 (%2): %3")
                     .arg(milestones.size() + 1)
                     .arg(step["op"].toString().left(40), QString::fromUtf8(error.what())));
        }
    }
    out.plan["steps"] = reusable;
    auto site = siteContext(w);
    reconcileEditConnections(w, site.get());
    validateParts(w.parts);
    auto loss = detailLoss(w);
    // Only the exact data produced by an explicit line or stock edit is
    // expected to differ. Other changes still need normal loss protection.
    for (const auto &[p, data] : reviewedDetails) {
        if (w.get(p) != source.get(p) || !w.tile(p) || *w.tile(p) != data)
            fail("A later step modified a reviewed detail at " + coords(p, ", ") + ".");
        loss.cells.removeAll(p);
    }
    if (loss.count())
        fail("This proposal would discard or strand a detail. " + loss.reason);
    if (!w.active->changes.empty() || w.intent != source.intent)
        validateSiteEdit(w);
    // The edit journal already contains the original before-image of every
    // touched section, including sections removed by resize. Count its cell
    // changes once instead of rescanning every block of both project versions.
    RevisionDiff changes;
    changes.parts = source.parts != w.parts;
    changes.objects = source.entities != w.entities;
    if (w.intent != source.intent)
        changes.changedIntent = compareDesigns(source, w).changedIntent;
    if (changes.changedIntent &&
        !std::ranges::any_of(steps, [](auto v) { return v.toObject()["op"] == "district"; }) &&
        w.intent != source.intent)
        fail("Revise excavation instructions in Placement instructions before applying this change.");
    QHash<Id, qint64> from, to;
    int dataOnly = 0;
    for (const auto &[key, before] : w.active->changes) {
        auto after = w.chunks.find(key);
        if (after == w.chunks.end() ? !before : before == after->second)
            continue;
        out.sections.append({key, QBitArray(4096)});
    }
    std::ranges::sort(out.sections, [](const auto &a, const auto &b) {
        return std::tie(a.key.y, a.key.z, a.key.x) < std::tie(b.key.y, b.key.z, b.key.x);
    });
    for (auto &diff : out.sections) {
        const auto key = diff.key;
        const auto &before = w.active->changes.at(key);
        auto after = w.chunks.find(key);
        for (int i = 0; i < 4096; i++) {
            Pos p = key * 16 + local(i);
            Id a = before ? before->cells[i] : 0, b = after == w.chunks.end() ? 0 : after->second->cells[i];
            if (a == b && (!a || (before->tiles.empty() && after->second->tiles.empty())))
                continue;
            if (a && b && metadata::sameCell(source, w, p))
                continue;
            if (!a)
                ++changes.added;
            else if (!b)
                ++changes.removed;
            else
                ++changes.updated;
            if (isProtected(site.get(), p))
                fail("Protected cell at " + coords(p, ", ") + ".");
            if (a == b)
                ++dataOnly;
            else {
                if (a)
                    ++from[a];
                if (b)
                    ++to[b];
            }
            diff.mask.setBit(i);
            ++diff.count;
            out.extent.add(p);
            if (out.changed.size() < 2048)
                out.changed.append(p);
        }
    }
    if (!out.extent.valid() && changes.changedIntent)
        out.extent = w.intent.bounds();
    out.editable = changes.added + changes.removed + changes.updated + changes.changedIntent > 0;
    for (auto &step : steps)
        if (!out.editable && step.toObject()["op"] != "check" && step.toObject()["op"] != "route")
            fail("This proposal makes no changes. Choose a different option.");
    auto review = issues(w, w.bounds());
    auto beforeItems = planMaterials(from).inventory, afterItems = planMaterials(to).inventory;
    auto p = prices(w);
    review["blocks"] = w.count;
    review["milestones"] = milestones;
    Object stock;
    for (auto v : milestones) {
        const auto m = v.toObject();
        if (m["op"] != "detail" || !m.contains("item"))
            continue;
        const auto item = m["item"].toString();
        const int net = stock.value(item).toInt() + m["after"].toInt() - m["before"].toInt();
        if (net)
            stock[item] = net;
        else
            stock.remove(item);
    }
    if (!stock.isEmpty())
        review["stock_delta"] = stock;
    review["added"] = changes.added;
    review["replaced"] = changes.updated;
    if (dataOnly)
        review["data_only"] = dataOnly;
    review["removed"] = changes.removed;
    review["changedIntent"] = changes.changedIntent;
    review["partsChanged"] = changes.parts;
    review["objectsChanged"] = changes.objects;
    review["extent"] = bounds(out.extent);
    review["removedItems"] = counts(beforeItems);
    review["requiredItems"] = counts(afterItems);
    review["costChange"] = cost(afterItems, p) - cost(beforeItems, p);
    review["editable"] = out.editable;
    if (out.editable && site) {
        auto impact = siteChanges(w, deliveryBounds(w));
        review["siteTotals"] = Object{{"excavation", impact.excavation},
                                      {"replacements", impact.replacements},
                                      {"additions", impact.additions},
                                      {"objects", impact.entities}};
    }
    out.report = review;
    w.commit();
    w.history.clear();
    return out;
}

void accept(World &w, const Preview &p) {
    const auto &a = p.baseline;
    if (!w.active || !p.editable)
        fail("Only a reviewed change can be applied inside an edit.");
    if (w.revision != p.revision || w.serial != p.serial || w.selection != p.selection ||
        w.chunks != a.chunks || w.extensions != a.extensions || w.parts != a.parts || w.intent != a.intent ||
        w.entities != a.entities || w.title != a.title || w.dataVersion != a.dataVersion)
        fail("The project or selection changed. Preview the proposal again.");
    adoptGeometry(w, p.model);
    // The preview already checked every changed tile and every object against
    // the same baseline. The review dialog shows each intentional data edit.
    if (p.report["data_only"].toInt())
        w.active->allowDetailChange = true;
    w.selection = p.model.selection;
}

} // namespace assist
