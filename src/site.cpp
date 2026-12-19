#include "site.h"
#include "details.h"
#include "editor.h"
#include "metadata.h"
#include "parts.h"
#include "planning.h"
#include "reconcile.h"

namespace {
const QString siteKey = "Survey";
void saveSite(World &w, const Survey &s) {
    Tag data;
    data["Anchor"] = metadata::point(s.anchor);
    data["Orientation"] = s.orientation;
    data["Name"] = s.name;
    data["Terrain"] = metadata::blob(projectBytes(s.terrain));
    auto &zones = data["Protected"] = Tag::array();
    for (auto b : s.protectedAreas)
        zones.list.push_back(metadata::box(b));
    w.extensions[siteKey] = std::move(data);
}
bool fillMaterial(Id id) {
    static const QSet<QString> earth = {"dirt",   "coarse_dirt", "stone",    "grass_block", "mud",
                                        "gravel", "sand",        "red_sand", "podzol",      "packed_mud",
                                        "clay",   "rooted_dirt", "dirt_path"};
    return earth.contains(base(nameOf(id)).section(':', -1));
}
} // namespace
SurveyRef siteContext(const World &w) {
    auto it = w.extensions.constFind(siteKey);
    if (it == w.extensions.cend())
        return {};
    // Project data is immutable between edits. Decode the survey only when it changes.
    static thread_local Tag previous;
    static thread_local SurveyRef current;
    if (current && previous == *it)
        return current;
    auto s = std::make_shared<Survey>();
    s->anchor = metadata::point(it->at("Anchor"));
    s->orientation = it->value("Orientation");
    if (s->orientation < 0 || s->orientation > 7 || it->at("Protected").list.size() > 4096)
        fail("Invalid survey orientation or protected regions");
    s->name = it->text("Name");
    s->terrain = loadProjectBytes(it->at("Terrain").bytes);
    if (!s->terrain.extensions.isEmpty() || !s->terrain.count)
        fail("Choose a nonempty survey without embedded projects.");
    for (const auto &z : it->at("Protected").list)
        s->protectedAreas.append(metadata::box(z));
    for (size_t i = 0; i < s->terrain.entities.list.size(); ++i) {
        const auto &obj = s->terrain.entities.list[i];
        auto p = entityCell(obj);
        if (!p)
            fail("A surveyed object has no usable coordinates.");
        auto footprint = entityFootprint(obj);
        if (auto support = entitySupport(obj)) {
            auto shift = *support - *p;
            footprint = Box(footprint.lo + glm::min(shift, Pos{}), footprint.hi + glm::max(shift, Pos{}));
        }
        Box(section(footprint.lo), section(footprint.hi)).each([&](Pos k) {
            s->objectSections[k].append(i);
        });
    }
    previous = *it;
    current = s;
    return s;
}
void attachSite(World &w, const World &terrain, Pos anchor, int orientation) {
    if (!legal(anchor) || orientation < 0 || orientation > 7)
        fail("Invalid survey anchor or orientation.");
    auto bounds = deliveryBounds(terrain);
    if (!terrain.count || !bounds.valid())
        fail("The survey must contain terrain.");
    Survey s;
    if (auto existing = siteContext(w))
        s.protectedAreas = existing->protectedAreas;
    s.anchor = anchor;
    s.orientation = orientation;
    s.name = terrain.title;
    s.terrain.title = s.name;
    s.terrain.dataVersion = terrain.dataVersion;
    if (!orientation && anchor == bounds.lo) {
        s.terrain.count = terrain.count;
        s.terrain.chunks = terrain.chunks;
        s.terrain.entities = terrain.entities;
    } else {
        Pattern data;
        data.copy(terrain, bounds);
        data.intent = {};
        if (orientation & 4)
            data.transform(Transform::MirrorX);
        for (int i = 0; i < (orientation & 3); ++i)
            data.transform(Transform::Rotate);
        data.stamp(s.terrain, anchor, false, false);
    }
    saveSite(w, s);
}
void protectSite(World &w, Box region, bool protect) {
    auto site = siteContext(w);
    if (!site || !region.valid() || !legal(region.lo) || !legal(region.hi))
        fail("Select a valid survey region.");
    auto areas = site->protectedAreas;
    if (protect && !areas.contains(region))
        areas.append(region);
    else if (!protect)
        areas.removeAll(region);
    if (areas.size() > 4096)
        fail("Limit protection to 4,096 regions.");
    auto &zones = w.extensions[siteKey]["Protected"] = Tag::array();
    for (auto b : areas)
        zones.list.push_back(metadata::box(b));
}

// Minecraft regenerates identities when a schematic is pasted. Compare
// furniture by position and payload as a multiset, preserving multiplicity.
QByteArray objectKey(const Tag &objects) {
    QList<QByteArray> values;
    for (auto object : objects.list) {
        for (auto k : {"UUID", "UUIDMost", "UUIDLeast", "uuid"})
            object.fields.erase(k);
        if (object.at("pos").type && !object.at("Pos").type) {
            object["Pos"] = object.at("pos");
            object.fields.erase("pos");
        }
        values << QCryptographicHash::hash(encode(object), QCryptographicHash::Sha256);
    }
    std::sort(values.begin(), values.end());
    return QCryptographicHash::hash(values.join(""), QCryptographicHash::Sha256);
}
SurveyObjects surveyObjects(const World &current, const World &w, Box scope, const World *previous) {
    SurveyObjects result;
    QSet<QByteArray> observedIDs;
    auto group = [&](const World &data, int column) {
        for (const auto &entity : data.entities.list) {
            auto pos = entityCell(entity);
            if (!pos)
                fail("An entity has no usable coordinates. Check the survey and proposal before issuing "
                     "work.");
            auto &group = result.groups[*pos];
            group[column].list.push_back(entity);
            if (column == 1) {
                entityFootprint(entity).each([&](Pos p) { result.occupied.insert(p); });
                if (entity.at("UUID").type) {
                    Tag id;
                    id["UUID"] = entity.at("UUID");
                    observedIDs.insert(encode(id));
                }
                if (auto q = entitySupport(entity))
                    entityFootprint(entity).each([&](Pos p) {
                        if (p != *pos && entity.text("id") == "minecraft:armor_stand")
                            return;
                        Pos backing = *q + (p - *pos);
                        if (scope.has(backing) && supportsEntity(entity, current.get(backing)) &&
                            (w.get(backing) || w.intent.clears(backing)) &&
                            !supportsEntity(entity, w.get(backing)))
                            result.occupied.insert(backing);
                    });
            }
        }
    };
    if (previous)
        group(*previous, 0);
    group(current, 1);
    group(w, 2);
    for (const auto &[pos, objects] : result.groups) {
        const auto &wanted = objects[2];
        if (wanted.list.empty() || !scope.has(pos) || result.occupied.contains(pos))
            continue;
        bool safe = true;
        for (const auto &obj : wanted.list) {
            auto name = obj.text("id");
            if (!QStringList{"minecraft:armor_stand", "minecraft:item_frame", "minecraft:glow_item_frame",
                             "minecraft:painting", "minecraft:block_display", "minecraft:item_display",
                             "minecraft:text_display"}
                     .contains(name) ||
                obj.at("Passengers").type || obj.at("Leash").type || obj.at("leash").type)
                safe = false;
            if (obj.at("UUID").type) {
                Tag id;
                id["UUID"] = obj.at("UUID");
                if (observedIDs.contains(encode(id)))
                    safe = false;
            }
            auto support = entitySupport(obj);
            if (support || name == "minecraft:armor_stand") {
                auto read = [&](Pos q) {
                    if (scope.has(q) && (w.get(q) || w.intent.clears(q)))
                        return w.get(q);
                    return current.get(q);
                };
                entityFootprint(obj).each([&](Pos p) {
                    if (read(p) || result.occupied.contains(p))
                        safe = false;
                    if (support && (p == pos || name != "minecraft:armor_stand") &&
                        !supportsEntity(obj, read(*support + (p - pos))))
                        safe = false;
                });
            }
        }
        if (safe)
            result.additions.insert(pos);
    }
    return result;
}

namespace {
enum Operation { Addition, Earth, Replacement, Excavation, Object, Blocked };
struct Location {
    Pos p;
    Operation operation;
};
using Locations = QList<Location>;

SiteChanges calculateChanges(const World &w, Box area, World *package, Locations *list) {
    SiteChanges out;
    auto s = siteContext(w);
    if (!s)
        fail("Attach a survey first.");
    if (package) {
        *package = World{};
        package->title = w.title;
        package->author = w.author;
        package->dataVersion = w.dataVersion;
        package->description = "Changes against " + s->name + " at " + coords(s->anchor, ", ");
    }
    if (!area.valid())
        return out;
    auto objects = surveyObjects(s->terrain, w, area);
    Set refused;
    auto blocked = [&](Pos p, bool unsafe = false) {
        if (!unsafe && !isProtected(s.get(), p) && !objects.occupied.contains(p))
            return false;
        if (refused.insert(p).second) {
            out.blocked << p;
            if (list)
                list->append({p, Blocked});
        }
        return true;
    };
    w.visit(area, [&](Pos p, Id id) {
        if (metadata::sameCell(w, s->terrain, p)) {
            ++out.same;
            return;
        }
        if (blocked(p))
            return;
        Operation op;
        if (s->terrain.get(p)) {
            ++out.replacements;
            op = Replacement;
            out.conflicts << p;
        } else if (fillMaterial(id)) {
            ++out.fill;
            op = Earth;
        } else {
            ++out.additions;
            op = Addition;
        }
        if (list)
            list->append({p, op});
        if (package)
            package->put(p, id, w.tile(p));
    });
    Map<QBitArray> clear;
    if (!w.intent.empty()) {
        auto coverage = coverageSections(w.intent, area);
        s->terrain.visit(area, [&](Pos p, Id) {
            if (w.get(p))
                return;
            auto cell = coverage.find(section(p));
            if (cell == coverage.end() || !cell->second.testBit(offset(p)) || blocked(p))
                return;
            ++out.excavation;
            out.conflicts << p;
            if (list)
                list->append({p, Excavation});
            if (package) {
                auto &mask = clear[section(p)];
                if (mask.isEmpty())
                    mask.resize(4096);
                mask.setBit(offset(p));
            }
        });
    }
    if (package)
        for (auto &[key, bits] : clear) {
            auto clip = Box(glm::max(area.lo, key * 16), glm::min(area.hi, key * 16 + 15));
            PlacementIntent piece;
            piece.regions.append({{}, Box(key * 16, key * 16 + 15), std::move(bits)});
            package->intent.append(piece.clipped(clip));
        }
    for (const auto &[p, group] : objects.groups) {
        const auto &wanted = group[2];
        if (!area.has(p) || wanted.list.empty())
            continue;
        if (!group[1].list.empty() && objectKey(wanted) == objectKey(group[1])) {
            out.same += wanted.list.size();
            continue;
        }
        if (blocked(p, !objects.additions.contains(p)))
            continue;
        out.entities += wanted.list.size();
        if (list)
            list->append({p, Object});
        if (package)
            package->entities.list.insert(package->entities.list.end(), wanted.list.begin(),
                                          wanted.list.end());
    }
    return out;
}
} // namespace
SiteChanges siteChanges(const World &w, Box area, World *package) {
    return calculateChanges(w, area, package, nullptr);
}
namespace {
SiteEditScope editScope(const World &w, const Survey &site) {
    const auto &before = *w.active;
    SiteEditScope scope;
    for (const auto &[key, chunk] : before.changes)
        scope.sections.insert(key);
    if (w.intent != before.intent) {
        auto old = coverageSections(before.intent, before.intent.bounds());
        auto now = coverageSections(w.intent, w.intent.bounds());
        for (const auto &[key, bits] : old)
            if (auto it = now.find(key); it == now.end() || it->second != bits)
                scope.sections.insert(key);
        for (const auto &[key, bits] : now)
            if (!old.contains(key))
                scope.sections.insert(key);
    }
    QSet<size_t> seen;
    for (auto k : scope.sections)
        if (auto it = site.objectSections.find(k); it != site.objectSections.end())
            for (auto i : it->second)
                if (!seen.contains(i)) {
                    seen.insert(i);
                    scope.retainedObjects.append(&site.terrain.entities.list[i]);
                }
    return scope;
}

template <class Fn> void visitSections(const World &w, const Survey &site, const Set &sections, Fn fn) {
    for (Pos k : sections) {
        auto proposal = w.chunks.find(k), survey = site.terrain.chunks.find(k);
        const auto *a = proposal == w.chunks.end() ? nullptr : proposal->second.get();
        const auto *b = survey == site.terrain.chunks.end() ? nullptr : survey->second.get();
        for (int i = 0; i < 4096; ++i) {
            auto now = a ? a->cells[i] : Id{};
            auto old = b ? b->cells[i] : Id{};
            if (now || old)
                fn(k * 16 + local(i), now, old);
        }
    }
}

void validateSite(const World &w, const Survey &site, const SiteEditScope *edit) {
    validateSurveySupports(site.terrain, w, site.protectedAreas, edit);
    auto checkObject = [&](Pos p) {
        if ((w.get(p) || w.intent.clears(p)) && !metadata::sameCell(w, site.terrain, p))
            fail("This edit affects an existing site object at " + coords(p, ", ") +
                 ". Move the edit or revise the site first.");
    };
    if (edit && w.entities == w.active->entities) {
        for (const auto *obj : edit->retainedObjects)
            entityFootprint(*obj).each(checkObject);
    } else if (!site.terrain.entities.list.empty() || !w.entities.list.empty()) {
        auto objects = surveyObjects(site.terrain, w, deliveryBounds(w));
        for (auto p : objects.occupied)
            checkObject(p);
        for (const auto &[p, group] : objects.groups)
            if (!group[2].list.empty() && (isProtected(&site, p) || objects.occupied.contains(p)) &&
                objectKey(group[2]) != objectKey(group[1]))
                fail("An existing object or protected area blocks placement at " + coords(p, ", ") + ".");
    }
    if (site.protectedAreas.isEmpty())
        return;
    auto check = [&](Pos p) {
        if ((w.get(p) || w.intent.clears(p)) && !metadata::sameCell(w, site.terrain, p))
            fail("This edit affects a protected site cell at " + coords(p, ", ") +
                 ". Move it or revise the protected area.");
    };
    if (edit) {
        visitSections(w, site, edit->sections, [&](Pos p, Id, Id) {
            if (isProtected(&site, p))
                check(p);
        });
    } else
        for (auto b : site.protectedAreas) {
            w.visit(b, [&](Pos p, Id) { check(p); });
            if (!w.intent.empty())
                site.terrain.visit(b, [&](Pos p, Id) { check(p); });
        }
}
} // namespace

void validateSiteEdit(const World &w) {
    if (auto site = siteContext(w))
        validateSite(w, *site, nullptr);
}

namespace {
QString summary(const SiteChanges &c) {
    return QString("%1 additions   ·   %2 new earth-material cells   ·   %3 replacements   ·   %4 "
                   "excavations\n%5 objects   ·   "
                   "%6 unchanged placements excluded")
        .arg(c.additions)
        .arg(c.fill)
        .arg(c.replacements)
        .arg(c.excavation)
        .arg(c.entities)
        .arg(c.same);
}
void placeSurvey(Editor &e) {
    auto path = QFileDialog::getOpenFileName(&e, "Choose read-only site survey", {},
                                             "Build files (*.strata *.bp *.litematic)");
    if (path.isEmpty())
        return;
    auto terrain = loadFile(path);
    auto bounds = deliveryBounds(terrain);
    if (!terrain.count)
        fail("No occupied site cells found.");
    QDialog d(&e);
    d.setWindowTitle("Align site survey");
    auto layout = new QFormLayout(&d);
    layout->setContentsMargins(20, 18, 20, 18);
    layout->addRow(new QLabel("World coordinates of the rotated minimum corner"));
    QSpinBox *coords[3];
    for (int i = 0; i < 3; i++) {
        auto n = coords[i] = new QSpinBox;
        n->setRange(-30000000, 30000000);
        n->setValue(bounds.lo[i]);
        layout->addRow(QString("XYZ").mid(i, 1), n);
    }
    auto turn = new QComboBox;
    for (int i = 0; i < 8; i++)
        turn->addItem(QString(i & 4 ? "Mirror X then %1°" : "%1°").arg(90 * (i & 3)));
    layout->addRow("Orientation", turn);
    auto buttons = new QDialogButtonBox(QDialogButtonBox::Ok | QDialogButtonBox::Cancel);
    layout->addRow(buttons);
    QObject::connect(buttons, &QDialogButtonBox::accepted, &d, &QDialog::accept);
    QObject::connect(buttons, &QDialogButtonBox::rejected, &d, &QDialog::reject);
    if (!d.exec())
        return;
    e.apply("Attach site", [&] {
        attachSite(e.w, terrain, {coords[0]->value(), coords[1]->value(), coords[2]->value()},
                   turn->currentIndex());
    });
    e.v->fit(false);
}
const QStringList operations{"Add", "Add earth material", "Replace", "Excavate", "Place object", "Blocked"};
QString describeCell(const World &w, Pos p) {
    auto id = w.get(p);
    if (!id)
        return "Air";
    QString description = nameOf(id);
    if (auto tile = w.tile(p)) {
        const auto &items = tile->at(tile->at("Items").type ? "Items" : "items");
        QStringList contents;
        for (const auto &item : items.list)
            contents << QString("%1 × %2")
                            .arg(item.value("count", item.value("Count", 1)))
                            .arg(item.text("id").section(':', -1));
        if (!contents.isEmpty())
            description += "  ·  " + contents.join(", ");
        else if (items.type)
            description += "  ·  Empty";
        else
            description += "  ·  Block data";
    }
    return description;
}

// Only format visible rows. A district revision can contain tens of thousands
// of coordinates and a detailed block state can be hundreds of characters.
struct LocationTable : QAbstractTableModel {
    const World &w, &terrain;
    const Locations &locations;
    QList<int> rows;
    LocationTable(const World &w, const World &terrain, const Locations &locations)
        : w(w), terrain(terrain), locations(locations) {}
    int rowCount(const QModelIndex & = {}) const override { return rows.size(); }
    int columnCount(const QModelIndex & = {}) const override { return 4; }
    QVariant headerData(int section, Qt::Orientation orientation, int role) const override {
        if (role != Qt::DisplayRole || orientation != Qt::Horizontal)
            return {};
        return QStringList{"X, Y, Z", "Operation", "Survey", "Proposal"}.at(section);
    }
    const Location &at(int row) const { return locations.at(rows.at(row)); }
    QVariant data(const QModelIndex &idx, int role) const override {
        if (!idx.isValid() || (role != Qt::DisplayRole && role != Qt::ToolTipRole))
            return {};
        const auto &[p, op] = at(idx.row());
        switch (idx.column()) {
        case 0:
            return coords(p, ", ");
        case 1:
            return operations.at(op);
        case 2:
            return describeCell(terrain, p);
        default:
            if (op == Object)
                return "Place object";
            return w.get(p) ? describeCell(w, p) : "Clear";
        }
    }
    void filter(int op, std::optional<Pos> area) {
        beginResetModel();
        rows.clear();
        for (int i = 0; i < locations.size(); ++i) {
            const auto &cell = locations.at(i);
            if ((op < 0 || cell.operation == op) && (!area || section(cell.p) == *area))
                rows.append(i);
        }
        endResetModel();
    }
};

void inspectLocations(Editor &e, const Survey &site, const Locations &list) {
    LocationTable model(e.w, site.terrain, list);
    QDialog d(&e);
    d.setObjectName("siteLocations");
    d.setWindowTitle("Inspect site changes");
    d.resize(740, 410);
    auto layout = new QVBoxLayout(&d);
    auto top = new QHBoxLayout;
    layout->addLayout(top);
    auto operation = new QComboBox, area = new QComboBox;
    operation->setObjectName("siteOperation");
    area->setObjectName("siteArea");
    top->addWidget(operation);
    top->addWidget(area, 1);
    auto total = new QLabel;
    top->addWidget(total);
    auto table = new QTableView;
    table->setObjectName("siteLocationsTable");
    table->setModel(&model);
    table->verticalHeader()->hide();
    table->setSelectionBehavior(QAbstractItemView::SelectRows);
    table->setSelectionMode(QAbstractItemView::SingleSelection);
    table->setColumnWidth(0, 130);
    table->setColumnWidth(1, 150);
    for (int i : {2, 3})
        table->horizontalHeader()->setSectionResizeMode(i, QHeaderView::Stretch);
    layout->addWidget(table);
    auto buttons = new QDialogButtonBox(QDialogButtonBox::Close);
    auto locate = buttons->addButton("Frame on model", QDialogButtonBox::ActionRole);
    locate->setObjectName("siteFrameLocation");
    layout->addWidget(buttons);
    QObject::connect(buttons, &QDialogButtonBox::rejected, &d, &QDialog::reject);
    QMap<int, int> counts;
    for (const auto &cell : list)
        ++counts[cell.operation];
    operation->addItem("All operations", -1);
    for (auto [op, count] : counts.asKeyValueRange())
        operation->addItem(QString("%1   ·   %2").arg(operations.at(op)).arg(count), op);
    QList<Pos> keys;
    auto refresh = [&] {
        auto i = area->currentIndex();
        model.filter(operation->currentData().toInt(), i > 0 ? std::optional(keys.at(i - 1)) : std::nullopt);
        total->setText(QString("%1 locations").arg(model.rows.size()));
        table->selectRow(0);
    };
    auto group = [&] {
        QSignalBlocker guard(area);
        area->clear();
        keys.clear();
        auto op = operation->currentData().toInt();
        Map<int> counts;
        for (const auto &cell : list)
            if (op < 0 || op == cell.operation)
                ++counts[section(cell.p)];
        for (const auto &[key, n] : counts)
            keys.append(key);
        std::sort(keys.begin(), keys.end(),
                  [](Pos a, Pos b) { return std::tie(a.x, a.z, a.y) < std::tie(b.x, b.z, b.y); });
        area->addItem("All areas");
        for (auto k : keys)
            area->addItem(QString("%1 to %2   ·   %3")
                              .arg(coords(k * 16, ", "), coords(k * 16 + 15, ", "))
                              .arg(counts.at(k)));
        refresh();
    };
    QObject::connect(operation, &QComboBox::currentIndexChanged, &d, group);
    QObject::connect(area, &QComboBox::currentIndexChanged, &d, refresh);
    group();
    // Reviewing a pending edit must leave the original selection and camera intact.
    auto &v = *e.v;
    QScopedValueRollback selection(e.w.selection);
    QScopedValueRollback target(v.target);
    QScopedValueRollback distance(v.distance);
    const auto oldLevel = v.planeOrigin.y;
    const bool oldCut = v.cut, oldTerrain = v.showTerrain;
    auto frame = [&] {
        if (!table->currentIndex().isValid())
            return;
        auto p = model.at(table->currentIndex().row()).p;
        e.w.selection = Box(p, p);
        v.showTerrain = true;
        v.layer(p.y, true);
        v.syncSurvey();
        v.fit(false);
        v.distance = std::max(v.distance, 9.f);
        // Keep the selection in the middle of the viewport unobscured.
        d.resize(d.width(), 240);
        d.move(e.mapToGlobal(QPoint(0, 0)));
        v.update();
    };
    QObject::connect(locate, &QPushButton::clicked, &d, frame);
    QObject::connect(table, &QTableView::activated, &d, frame);
    d.exec();
    if (v.showTerrain != oldTerrain) {
        v.showTerrain = oldTerrain;
        v.rebuild = true;
    }
    if (v.planeOrigin.y != oldLevel || v.cut != oldCut)
        v.layer(oldLevel, oldCut);
    v.update();
}

bool reviewFailure(Editor &e, const SupportFailure &problem) {
    auto &v = *e.v;
    QScopedValueRollback selection(e.w.selection, std::optional(Box(problem.detail, problem.edit)));
    QScopedValueRollback target(v.target);
    QScopedValueRollback distance(v.distance);
    QScopedValueRollback details(v.peerCells, QList<Pos>{problem.detail});
    QScopedValueRollback edits(v.peerClashes, QList<Pos>{problem.edit});
    v.fit(false);
    v.distance = std::max(v.distance, 9.f);
    QMessageBox box(QMessageBox::Warning, "Keep site support", QString::fromUtf8(problem.what()),
                    QMessageBox::Cancel, &e);
    box.setObjectName("siteSupportReview");
    box.setInformativeText("Blue marks the affected detail. Red marks the proposed edit.");
    box.setTextFormat(Qt::PlainText);
    QTimer::singleShot(0, &box, [&] { box.move(e.mapToGlobal(QPoint(0, 0))); });
    box.exec();
    v.update();
    return false;
}
} // namespace

bool reviewSiteEdit(Editor &e) {
    const auto &w = e.w;
    auto site = siteContext(w);
    if (!w.active || !site)
        return true;
    const auto &before = *w.active;
    const auto previous = before.extensions.constFind(siteKey);
    const auto current = w.extensions.constFind(siteKey);
    bool newSite = previous == before.extensions.cend() || previous->at("Terrain") != current->at("Terrain");
    bool sameSite = !newSite && *previous == *current;
    if (sameSite && before.changes.empty() && w.intent == before.intent && before.entities == w.entities)
        return true;
    auto edit = newSite ? SiteEditScope{} : editScope(w, *site);
    try {
        validateSite(w, *site, sameSite ? &edit : nullptr);
    } catch (const SupportFailure &problem) {
        return reviewFailure(e, problem);
    }
    SiteChanges changes;
    Locations list;
    if (newSite)
        changes = calculateChanges(w, deliveryBounds(w), nullptr, &list);
    else {
        visitSections(w, *site, edit.sections, [&](Pos p, Id now, Id existing) {
            if ((!now && (!existing || !w.intent.clears(p))) || metadata::sameCell(w, site->terrain, p))
                return;
            auto at = before.changes.find(section(p));
            const Chunk *old = at == before.changes.end() ? nullptr : at->second.get();
            auto prior = at == before.changes.end() ? now : old ? old->cells[offset(p)] : Id{};
            if (prior == now) {
                if (!now && before.intent.clears(p))
                    return;
                if (now) {
                    if (at == before.changes.end())
                        return;
                    auto tile = w.tile(p);
                    auto was = old->tiles.find(offset(p));
                    if (tile ? was != old->tiles.end() && was->second == *tile : was == old->tiles.end())
                        return;
                }
            }
            if (!now) {
                ++changes.excavation;
                list.append({p, Excavation});
            } else if (existing) {
                ++changes.replacements;
                list.append({p, Replacement});
            } else if (fillMaterial(now)) {
                ++changes.fill;
                list.append({p, Earth});
            } else {
                ++changes.additions;
                list.append({p, Addition});
            }
        });
    }
    auto changed = changes.excavation + changes.replacements;
    if (!changed)
        return true;
    auto first = std::ranges::find_if(list, [](const Location &cell) {
                     return cell.operation == Replacement || cell.operation == Excavation;
                 })->p;
    QMessageBox box(QMessageBox::Warning, "Review site changes",
                    QString("This edit affects %1 existing site blocks.").arg(changed), QMessageBox::Cancel,
                    &e);
    box.setObjectName("siteReview");
    box.setTextFormat(Qt::PlainText);
    box.setInformativeText(summary(changes) + "\nFirst change    " + coords(first, ", ") + "\n" +
                           describeCell(site->terrain, first) + " → " +
                           (w.get(first) ? describeCell(w, first) : "Clear"));
    auto inspect = box.addButton("Inspect locations…", QMessageBox::ActionRole);
    auto ok = box.addButton("Apply to proposal", QMessageBox::AcceptRole);
    box.setDefaultButton(QMessageBox::Cancel);
    for (;;) {
        box.exec();
        if (box.clickedButton() != inspect)
            return box.clickedButton() == ok;
        inspectLocations(e, *site, list);
    }
}

void showSite(Editor &e) {
    try {
        auto site = siteContext(e.w);
        if (!site) {
            placeSurvey(e);
            return;
        }
        QDialog d(&e);
        d.setWindowTitle("Survey and proposal");
        d.setObjectName("siteDialog");
        auto layout = new QVBoxLayout(&d);
        layout->setSpacing(9);
        layout->setContentsMargins(20, 18, 20, 18);
        auto add = [&](QString text, auto fn) {
            auto btn = new QPushButton(text);
            btn->setAutoDefault(false);
            layout->addWidget(btn);
            QObject::connect(btn, &QPushButton::clicked, &d, fn);
            return btn;
        };
        auto title = new QLabel(QString("%1   ·   %2 blocks   ·   anchor %3   ·   %4%5°")
                                    .arg(site->name)
                                    .arg(site->terrain.count)
                                    .arg(coords(site->anchor, ", "))
                                    .arg(site->orientation & 4 ? "Mirror X + " : "")
                                    .arg(90 * (site->orientation & 3)));
        title->setTextFormat(Qt::PlainText);
        title->setToolTip(title->text());
        title->setText(title->fontMetrics().elidedText(title->text(), Qt::ElideMiddle, 600));
        layout->addWidget(title);
        Locations list;
        auto changes = calculateChanges(e.w, deliveryBounds(e.w), nullptr, &list);
        layout->addWidget(new QLabel(summary(changes)));
        add("Inspect changes by operation and area…", [&] {
            d.hide();
            inspectLocations(e, *site, list);
            d.show();
        })->setEnabled(!list.empty());
        auto protectedList = new QListWidget;
        for (auto b : site->protectedAreas)
            protectedList->addItem(coords(b.lo, ", ") + "    to    " + coords(b.hi, ", "));
        protectedList->setVisible(!site->protectedAreas.empty());
        protectedList->setAccessibleName("Protected areas");
        layout->addWidget(new QLabel(site->protectedAreas.empty()
                                         ? "No protected areas. Select a region in the editor to protect it."
                                         : "Protected areas    ·    Double-click or press Enter to frame"));
        layout->addWidget(protectedList);
        protectedList->setMaximumHeight(95);
        QObject::connect(protectedList, &QListWidget::itemActivated, &d, [&](QListWidgetItem *item) {
            d.accept();
            e.setSelection(site->protectedAreas.at(protectedList->row(item)));
            e.v->fit(false);
        });
        add("Protect current selection", [&] {
            if (!e.w.selection)
                return;
            d.accept();
            e.apply("Protect area", [&] { protectSite(e.w, *e.w.selection, true); });
        })->setEnabled(e.w.selection.has_value());
        auto remove = add("Remove selected protection", [&] {
            auto i = protectedList->currentRow();
            if (i < 0)
                return;
            d.accept();
            e.apply("Remove protection", [&] { protectSite(e.w, site->protectedAreas.at(i), false); });
        });
        remove->setEnabled(false);
        QObject::connect(protectedList, &QListWidget::currentRowChanged, &d,
                         [remove](int row) { remove->setEnabled(row >= 0); });
        add(e.v->showTerrain ? "Hide survey in viewport" : "Show survey in viewport", [&] {
            e.v->showTerrain = !e.v->showTerrain;
            e.v->rebuild = true;
            e.v->update();
            d.accept();
        });
        add("Review change materials…", [&] {
            d.accept();
            e.showMaterials();
        });
        for (QString target : {"litematic", "bp"})
            add("Export changes   ·   ." + target, [&, target] {
                d.accept();
                if (hasInstalledObjects(e.w))
                    showReconciliation(e);
                else
                    e.exportTo(target, false, false, true);
            });
        add("Replace survey…", [&] { d.done(3); });
        add("Detach survey", [&] {
            d.accept();
            e.apply("Detach survey", [&] { e.w.extensions.remove(siteKey); });
        });
        auto close = new QDialogButtonBox(QDialogButtonBox::Close);
        layout->addWidget(close);
        QObject::connect(close, &QDialogButtonBox::rejected, &d, &QDialog::reject);
        if (d.exec() == 3)
            placeSurvey(e);
    } catch (const std::exception &ex) {
        QMessageBox::warning(&e, "Survey", ex.what());
    }
}
