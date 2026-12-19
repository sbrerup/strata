#include "alternatives.h"
#include "detailpanel.h"
#include "details.h"
#include "editor.h"
#include "placement.h"
#include "planning.h"
#include "site.h"
#include "style.h"

namespace {
const QStringList forms{"gable", "hip", "flat"};
const QStringList floors{"plain", "border", "checker"};
const QStringList &shapes(bool floor) {
    return floor ? floors : forms;
}
const QStringList &materials(bool stair) {
    // Suggestions may only choose passive blocks and stair materials. They
    // never supply NBT, coordinates, free-form state strings or operations.
    static const auto allowed = [] {
        std::array<QStringList, 2> result;
        for (auto key : blockRegistry().keys()) {
            bool stairs = key.endsWith("_stairs");
            if (stairs || key.endsWith("_planks") || key.endsWith("_bricks") || key.endsWith("_concrete") ||
                key.endsWith("_terracotta") || key.endsWith("_wool") ||
                QStringList{"stone", "bricks", "granite", "andesite", "diorite", "cobblestone", "glass",
                            "smooth_stone", "diamond_block", "gold_block", "quartz_block", "terracotta"}
                    .contains(key))
                result[stairs].append("minecraft:" + key);
        }
        return result;
    }();
    return allowed[stair];
}

struct Proposal {
    bool floor;
    int shape;
    QString main, trim;
    bool stairs() const { return !floor && shape != 2; }
};
QJsonObject description(const Proposal &p) {
    return {{"format", "strata-option-1"},
            {"type", p.floor ? "floor" : "roof"},
            {"shape", shapes(p.floor).at(p.shape)},
            {"material", p.main},
            {"trim", p.trim}};
}
Proposal parse(QByteArray text) {
    if (text.size() > 4096 || text.contains('\\') || text.count('"') != 20)
        fail("Use five plain string fields in a JSON object up to 4 KiB.");
    auto doc = QJsonDocument::fromJson(text);
    auto json = doc.object();
    bool floor = json.value("type") == "floor";
    Proposal p{floor, int(shapes(floor).indexOf(json.value("shape").toString())),
               json.value("material").toString(), json.value("trim").toString()};
    if (p.shape < 0 || !materials(p.stairs()).contains(p.main) || !materials(false).contains(p.trim) ||
        json != description(p))
        fail("Use the exact schema and the allowed shape and material IDs from the brief.");
    return p;
}

using Prices = QMap<QString, double>;
struct Estimate {
    Quantities quantities;
    int blocks = 0, stacks = 0, careful = 0, rows = 0, peak = 0;
    QList<int> front, side;
    double cost(const Prices &prices) const {
        double n = 0;
        for (auto [item, count] : quantities.asKeyValueRange())
            n += count * prices.value(item, 1.);
        return n;
    }
};
Estimate estimate(const Pattern &pattern) {
    Estimate out;
    out.front.fill(0, pattern.size.x);
    out.side.fill(0, pattern.size.z);
    QHash<Id, qint64> counts;
    QSet<int> rows;
    QHash<Id, bool> directional;
    for (const auto &[point, id] : pattern.blocks) {
        ++counts[id];
        rows.insert(point.y);
        out.front[point.x] = std::max(out.front[point.x], point.y + 1);
        out.side[point.z] = std::max(out.side[point.z], point.y + 1);
        out.peak = std::max(out.peak, point.y + 1);
        if (!directional.contains(id)) {
            auto options = stateOptions(id);
            directional[id] =
                options.contains("facing") || options.contains("rotation") || options.contains("axis");
        }
        out.careful += directional[id] || point.y >= 4;
    }
    out.blocks = pattern.blocks.size();
    out.rows = rows.size();
    out.quantities = planMaterials(counts).inventory;
    for (auto [item, n] : out.quantities.asKeyValueRange()) {
        auto limit = stackLimit(item);
        out.stacks += (n + limit - 1) / limit;
    }
    return out;
}

QPixmap profile(const Estimate &before, const Estimate &after) {
    QPixmap out(370, 60);
    out.fill(QColor("#1b1e24"));
    QPainter painter(&out);
    int peak = std::max(1, std::max(before.peak, after.peak));
    for (int i = 0; i < 2; ++i) {
        int left = 8 + 185 * i;
        auto draw = [&](const QList<int> &heights, QColor color) {
            double step = 168. / heights.size();
            QPolygonF points;
            for (int j = 0; j < heights.size(); j++) {
                double y = 54. - 34. * heights[j] / peak;
                points << QPointF(left + step * j, y) << QPointF(left + step * (j + 1), y);
            }
            painter.setPen(QPen(color, 2));
            painter.drawPolyline(points);
        };
        painter.setPen(QColor("#cdd5de"));
        painter.drawText(left, 14, i ? "Side" : "Front");
        draw(i ? before.side : before.front, QColor("#9aa2ac"));
        draw(i ? after.side : after.front, QColor("#6de5c1"));
    }
    return out;
}

Pattern option(const Proposal &p, Pos s) {
    auto main = block(p.main), trim = block(p.trim);
    if (p.stairs())
        return roofOption(s, main, trim, p.shape == 1);
    Pattern result;
    result.size = {s.x, 1, s.z};
    for (int z = 0; z < s.z; z++)
        for (int x = 0; x < s.x; x++) {
            bool edge = x == 0 || z == 0 || x == s.x - 1 || z == s.z - 1;
            bool accent = p.floor && p.shape == 2 ? (x + z) % 2 : (!p.floor || p.shape == 1) && edge;
            result.blocks[{x, 0, z}] = accent ? trim : main;
        }
    return result;
}
void checkScope(const World &w, Box area, const Pattern &next) {
    Box target(area.lo, area.lo + next.size - 1);
    if (!legal(target.hi))
        fail("The new roof exceeds the project limits.");
    w.visit(area, [&](Pos p, Id) {
        if (w.tile(p))
            fail("The replacement would remove block data at " + coords(p) + ". Exclude it first.");
    });
    w.visit(target, [&](Pos p, Id) {
        if (!area.has(p))
            fail("An existing block above the selection obstructs this roof at " + coords(p) + ".");
    });
    for (const auto &entity : w.entities.list)
        if (entityInside(entity, area) || entityInside(entity, target))
            fail("This area contains an entity. Move or exclude it before replacing the selection.");
}

} // namespace

// Feet can occupy the space above a selected floor or a supported ladder rung.
// A valid node still needs clear headroom. Steps only change level along a
// straight stair, so low ceilings and walking up the side of a stair fail.
WalkRoute traceRoute(const std::function<Id(Pos)> &get, Box area, Pos start, Pos finish,
                     WalkOptions options) {
    if (!area.valid() || area.volume() > 1000000)
        fail("Select a route area of up to one million blocks.");
    const auto up = dirs[2];
    struct Block {
        bool clear = false, floor = false, ladder = false, door = false, partial = false;
        Pos facing{};
        bool stair = false;
    };
    QHash<Id, Block> cache;
    auto classify = [&](Id id) {
        if (auto i = cache.constFind(id); i != cache.cend())
            return *i;
        auto name = base(nameOf(id));
        auto props = stateDefaults(id);
        auto dir = props.value("facing");
        Block b;
        b.facing = dir == "north" ? dirs[5] : dir == "south" ? dirs[4] : dir == "east" ? dirs[0] : dirs[1];
        b.door = name.endsWith("_door");
        b.ladder = name == "minecraft:ladder";
        b.stair =
            name.endsWith("_stairs") && props.value("half") == "bottom" && props.value("shape") == "straight";
        b.floor = b.stair || supportsFace(id, up);
        b.clear = !id || name == "minecraft:light" || name == "minecraft:cave_air" ||
                  name == "minecraft:torch" || name == "minecraft:wall_torch" || name.endsWith("rail") ||
                  (b.door &&
                   (props.value("open") == "true" || (options.openDoors && name != "minecraft:iron_door"))) ||
                  (b.ladder && options.ladders);
        b.partial = name.endsWith("_stairs") || name.endsWith("_slab") || name.endsWith("_trapdoor") ||
                    name.endsWith("_carpet") || name.endsWith("_pane") || name.endsWith("_fence") ||
                    name.endsWith("_wall") || name.endsWith("rail") || name == "minecraft:snow" ||
                    name == "minecraft:chain";
        cache.insert(id, b);
        return b;
    };
    auto clear = [&](Pos p) {
        auto id = get(p);
        auto b = classify(id);
        if (!b.clear)
            return false;
        if (b.ladder)
            return supportsFace(get(p - b.facing), b.facing);
        if (b.door) {
            bool upper = stateDefaults(id).value("half") == "upper";
            auto other = get(upper ? p - up : p + up);
            return base(nameOf(other)) == base(nameOf(id)) && classify(other).clear &&
                   stateDefaults(other).value("half") == (upper ? "lower" : "upper");
        }
        return true;
    };
    WalkRoute result;
    Set nodes;
    QSet<QByteArray> signatures;
    for (int x = area.lo.x; x <= area.hi.x; x++)
        for (int z = area.lo.z; z <= area.hi.z; z++) {
            QByteArray column;
            bool covered = false;
            for (int y = area.hi.y; y >= area.lo.y - 1; --y) {
                Pos floor{x, y, z};
                auto id = get(floor);
                if (!id)
                    continue;
                auto b = classify(id);
                if (y >= area.lo.y) {
                    column.append(reinterpret_cast<const char *>(&id), sizeof(id));
                    column.append(reinterpret_cast<const char *>(&y), sizeof(y));
                    if (b.ladder && clear(floor) && clear(floor + up))
                        nodes.insert(floor);
                }
                if (b.stair)
                    ++result.stairs;
                if (!b.floor)
                    continue;
                if (clear(floor + up) && clear(floor + 2 * up)) {
                    nodes.insert(floor + up);
                    ++result.floors;
                    if (covered)
                        ++result.interior;
                } else if (b.stair)
                    ++result.blocked;
                covered = true;
            }
            if (!column.isEmpty()) {
                ++result.columns;
                if (signatures.contains(column))
                    ++result.repeated;
                signatures.insert(column);
            }
        }
    auto issue = [&](Pos p) {
        if (!clear(p))
            return p;
        if (!clear(p + up))
            return p + up;
        return p - up;
    };
    Set uncertain;
    auto uncertainty = [&](Pos p) {
        if (classify(get(p)).partial && uncertain.insert(p).second)
            result.uncertain << p;
    };
    Box allowed(area.lo, area.hi + up);
    if (!allowed.has(start) || !allowed.has(finish)) {
        result.reason = "Choose feet positions inside the selected footprint and height range.";
        return result;
    }
    if (!nodes.contains(start)) {
        result.obstacle = issue(start);
        result.reason = "Start needs a supported floor or ladder and two clear cells.";
    } else {
        std::deque<Pos> queue{start};
        Map<Pos> previous{{start, start}};
        Pos last = start;
        // Remember the blocked edge closest to the destination while exploring
        // all legal detours. An invalid endpoint should still show the approach.
        double closest = std::numeric_limits<double>::infinity();
        auto blocked = [&](Pos from, Pos toward, Pos problem) {
            if (!allowed.has(toward))
                return;
            auto delta = glm::dvec3(toward - finish);
            double distance = glm::dot(delta, delta);
            if (distance < closest) {
                closest = distance;
                last = from;
                result.obstacle = problem;
            }
        };
        while (!queue.empty()) {
            auto p = queue.front();
            queue.pop_front();
            if (p == finish) {
                last = p;
                result.obstacle.reset();
                result.length = 0;
                break;
            }
            auto visit = [&](Pos q) {
                if (previous.emplace(q, p).second)
                    queue.push_back(q);
            };
            for (auto d : dirs) {
                auto q = p + d;
                if (d.y) {
                    auto lower = d.y > 0 ? p : q;
                    if (!classify(get(lower)).ladder)
                        continue;
                    if (nodes.contains(q))
                        visit(q);
                    else
                        blocked(p, q, issue(q));
                    continue;
                }
                if (nodes.contains(q))
                    visit(q);
                else
                    blocked(p, q, issue(q));
                for (int dy : {-1, 1}) {
                    auto next = q + dy * up;
                    auto lower = dy < 0 ? next : p, higher = dy < 0 ? p : next;
                    auto step = classify(get(higher - up));
                    if (!step.stair || step.facing != dy * d)
                        continue;
                    if (!clear(lower + 2 * up))
                        blocked(p, next, lower + 2 * up);
                    else if (!nodes.contains(next))
                        blocked(p, next, issue(next));
                    else
                        visit(next);
                }
            }
        }
        if (result.length < 0)
            result.reason = "No continuous walking route found inside this area.";
        for (Pos p = last;; p = previous.at(p)) {
            result.path.prepend(p);
            if (p == start)
                break;
            auto prev = previous.at(p);
            if (p.x == prev.x && p.z == prev.z)
                ++result.vertical;
            else if (result.length >= 0)
                ++result.length;
        }
    }
    // When the disabled action itself prevents access, trace the permitted
    // route up to that door or rung instead of pointing at a neighboring wall.
    if (result.length < 0 && (!options.openDoors || !options.ladders)) {
        auto relaxed = traceRoute(get, area, start, finish);
        if (relaxed.length >= 0) {
            for (int i = 0; i < relaxed.path.size(); ++i) {
                Pos p = relaxed.path[i];
                if (clear(p) && clear(p + up))
                    continue;
                result.path = relaxed.path.mid(0, i);
                result.obstacle = issue(p);
                result.reason = classify(get(*result.obstacle)).door
                                    ? "This route requires opening a door."
                                    : "This route requires climbing a ladder.";
                break;
            }
        }
    }
    if (result.obstacle) {
        auto p = *result.obstacle;
        auto id = get(p);
        result.reason += " Inspect " + coords(p, ", ") + " · " +
                         (id ? base(nameOf(id)).section(':', -1) : "missing support") + ".";
        uncertainty(p);
    }
    for (auto p : result.path) {
        uncertainty(p - up);
        uncertainty(p);
        uncertainty(p + up);
    }
    return result;
}
void showRoute(Editor &editor, const WalkRoute &route) {
    Box frame;
    for (auto p : route.path)
        frame.add(p);
    if (route.obstacle)
        frame.add(*route.obstacle);
    if (!frame.valid())
        return;
    auto v = editor.v;
    if (v->cut && frame.hi.y > v->planeOrigin.y)
        v->layer(v->planeOrigin.y, false);
    QScopedValueRollback selection(editor.w.selection, std::optional<Box>(frame));
    v->fit(false);
    v->routeRevision = editor.w.revision;
    v->routePath = route.path;
    v->routeUncertain = route.uncertain;
    v->routeObstacle = route.obstacle;
    v->update();
}
namespace {
template <class T> T *named(T *widget, QString name) {
    widget->setObjectName(name);
    return widget;
}
QLabel *message(QString text = {}) {
    auto label = new QLabel(text);
    label->setWordWrap(true);
    label->setTextFormat(Qt::PlainText);
    return label;
}
void routePanel(Editor &editor, QDialog &dialog, QVBoxLayout *layout, Box area) {
    layout->addWidget(
        message("Enter feet coordinates. Trace the proposal and survey within this footprint. "
                "Straight stairs must face uphill. Verify partial blocks, jumps, doors, "
                "water and moving parts in Minecraft. Amber marks partial blocks. Red marks stops."));
    auto form = new QFormLayout;
    layout->addLayout(form);
    auto coordinates = [&](QString label, Pos initial) {
        auto row = new QHBoxLayout;
        QList<QSpinBox *> fields;
        for (int i = 0; i < 3; i++) {
            auto axis = QString("XYZ").mid(i, 1);
            auto value = named(new QSpinBox, label + axis);
            value->setRange(-30000000, 30000000);
            value->setPrefix(axis + " ");
            value->setValue(initial[i]);
            row->addWidget(value);
            fields.append(value);
        }
        form->addRow(label, row);
        return [fields] { return Pos(fields[0]->value(), fields[1]->value(), fields[2]->value()); };
    };
    auto start = coordinates("Start", area.lo + Pos(0, 1, 0));
    auto end = coordinates("End", {area.hi.x, area.lo.y + 1, area.hi.z});
    auto controls = new QHBoxLayout;
    layout->addLayout(controls);
    auto doors = named(new QCheckBox("Allow opening wooden doors"), "routeDoors");
    auto ladders = named(new QCheckBox("Allow ladders"), "routeLadders");
    for (auto toggle : {doors, ladders}) {
        toggle->setChecked(true);
        controls->addWidget(toggle);
    }
    auto run = named(new QPushButton("Analyze"), "analyzeRoute");
    auto inspect = named(new QPushButton("Show in model"), "showRoute");
    inspect->setEnabled(false);
    controls->addWidget(run);
    controls->addWidget(inspect);
    auto summary = named(message(), "routeSummary");
    layout->addWidget(summary);
    layout->addStretch();
    auto route = std::make_shared<WalkRoute>();
    auto invalidate = [=] {
        inspect->setEnabled(false);
        summary->clear();
    };
    for (auto field : layout->parentWidget()->findChildren<QSpinBox *>())
        QObject::connect(field, &QSpinBox::valueChanged, summary, invalidate);
    for (auto toggle : {doors, ladders})
        QObject::connect(toggle, &QCheckBox::toggled, summary, invalidate);
    QObject::connect(inspect, &QPushButton::clicked, summary, [=, &editor, &dialog] {
        showRoute(editor, *route);
        dialog.reject();
    });
    QObject::connect(run, &QPushButton::clicked, summary, [=, &editor] {
        QString text;
        invalidate();
        try {
            auto survey = siteContext(editor.w);
            auto &r = *route;
            r = traceRoute([&](Pos p) { return siteBlock(editor.w, survey.get(), p); }, area, start(), end(),
                           {doors->isChecked(), ladders->isChecked()});
            inspect->setEnabled(!r.path.isEmpty() || r.obstacle.has_value());
            text = r.length < 0 ? r.reason
                                : QString("Route found in %1 horizontal steps and %2 ladder steps.")
                                      .arg(r.length)
                                      .arg(r.vertical);
            if (!r.uncertain.isEmpty())
                text += QString("\nInspect %1 partial blocks, first at %2.")
                            .arg(r.uncertain.size())
                            .arg(coords(r.uncertain.first(), ", "));
            text +=
                QString("\n\n%1 usable floor cells, including %2 under cover.\n%3 straight stairs, %4 with "
                        "blocked headroom.\n%5 of %6 occupied columns repeat a previous column exactly.")
                    .arg(r.floors)
                    .arg(r.interior)
                    .arg(r.stairs)
                    .arg(r.blocked)
                    .arg(r.repeated)
                    .arg(r.columns);
            auto lights = lightCheck(editor.assets, editor.w, area, 8);
            text +=
                QString("\n%1 of %2 sampled floors have estimated block light below 8. Skylight excluded.")
                    .arg(lights.below)
                    .arg(lights.checked);
        } catch (const std::exception &ex) {
            text += "\n" + QString(ex.what());
        }
        summary->setText(text.trimmed());
    });
}
} // namespace

void showAlternatives(Editor &editor) {
    auto &w = editor.w;
    auto bounds = w.selection.value_or(w.bounds().valid() ? w.bounds() : editor.v->visibleBounds());
    if (!bounds.valid()) {
        editor.notify("Select a footprint or room to compare.");
        return;
    }
    QDialog d(&editor);
    d.setObjectName("alternativesDialog");
    d.setWindowTitle("Compare alternatives");
    d.resize(790, 545);
    auto layout = new QVBoxLayout(&d);
    auto tabs = named(new QTabWidget, "analysisTabs");
    layout->addWidget(tabs, 1);
    auto tab = [&](QString title) {
        auto p = new QWidget;
        auto inner = new QVBoxLayout(p);
        tabs->addTab(p, title);
        return inner;
    };
    auto compare = tab("Alternatives");
    auto costs = tab("Item prices");
    auto route = tab("Routes and interior");
    auto local = tab("Local proposal");
    routePanel(editor, d, route, w.selection.value_or(editor.v->visibleBounds()));
    auto status = named(message(), "alternativeStatus");
    layout->addWidget(status);
    auto actions = new QHBoxLayout;
    layout->addLayout(actions);
    actions->addStretch();
    auto cancel = new QPushButton("Close");
    auto apply = named(new QPushButton("Apply selected option"), "export");
    actions->addWidget(cancel);
    actions->addWidget(apply);
    QObject::connect(cancel, &QPushButton::clicked, &d, &QDialog::reject);
    auto row = new QHBoxLayout;
    compare->addLayout(row);
    auto mode = named(new QComboBox, "alternativeMode");
    mode->addItems({"Roof", "Floor"});
    mode->setCurrentIndex(bounds.size().y == 1 ? 1 : 0);
    row->addWidget(mode);
    auto target = named(message(), "targetCost");
    row->addWidget(target, 1);
    auto table = named(new QTableWidget(4, 6), "alternativeRows");
    table->setHorizontalHeaderLabels({"Design", "Items", "Stacks", "Complex¹", "Cost", "Change"});
    table->horizontalHeader()->setSectionResizeMode(QHeaderView::Stretch);
    table->verticalHeader()->hide();
    table->setEditTriggers(QAbstractItemView::NoEditTriggers);
    table->setSelectionBehavior(QAbstractItemView::SelectRows);
    table->setSelectionMode(QAbstractItemView::SingleSelection);
    table->setMaximumHeight(160);
    for (int i = 0; i < 4; i++)
        for (int j = 0; j < 6; j++)
            table->setItem(i, j, new QTableWidgetItem);
    compare->addWidget(table);
    auto panel = new QHBoxLayout;
    compare->addLayout(panel, 1);
    auto image = new QLabel;
    image->setFixedSize(270, 218);
    panel->addWidget(image);
    auto controls = new QVBoxLayout;
    panel->addLayout(controls, 1);
    auto form = new QFormLayout;
    controls->addLayout(form);
    auto main = named(new QComboBox, "alternativeMaterial");
    auto trim = named(new QComboBox, "alternativeTrim");
    form->addRow("Material", main);
    form->addRow("Trim", trim);
    auto change = named(message(), "alternativeScope");
    controls->addWidget(change);
    auto silhouette = named(new QLabel, "optionProfile");
    silhouette->setToolTip(
        "Front and side outlines. Gray shows the current design. Mint shows the proposal.");
    controls->addWidget(silhouette);
    controls->addWidget(message("¹ Blocks requiring orientation or placed four or more levels above the "
                                "base. Counts and prices estimate construction from scratch."));
    controls->addStretch();

    costs->addWidget(message("Set relative prices per item. Unpriced items cost one unit each. Prices are "
                             "saved in this project when you apply an option."));
    auto priceRows = named(new QTableWidget(0, 6), "priceRows");
    costs->addWidget(priceRows, 1);
    priceRows->verticalHeader()->hide();
    priceRows->setEditTriggers(QAbstractItemView::NoEditTriggers);
    priceRows->verticalHeader()->setDefaultSectionSize(38);
    priceRows->horizontalHeader()->setSectionResizeMode(0, QHeaderView::Stretch);
    for (int i = 1; i < 6; i++)
        priceRows->setColumnWidth(i, i == 1 ? 115 : 80);

    local->addWidget(
        message("Optional offline workflow. Save a JSON brief for a local design tool or AI model. The brief "
                "includes dimensions, quantities, prices and permitted materials. Strata sends nothing. "
                "Paste a five-field proposal below to edit it in Alternatives before applying."));
    auto draft = named(new QPlainTextEdit, "proposalJson");
    local->addWidget(draft, 1);
    auto transfer = new QHBoxLayout;
    local->addLayout(transfer);
    auto save = new QPushButton("Save brief…");
    auto load = new QPushButton("Load JSON…");
    auto inspect = named(new QPushButton("Review proposal"), "reviewProposal");
    transfer->addWidget(save);
    transfer->addWidget(load);
    transfer->addStretch();
    transfer->addWidget(inspect);
    auto errors = named(message(), "proposalStatus");
    local->addWidget(errors);
    Prices prices;
    auto stored = w.extensions.value("UnitPrices");
    for (const auto &[key, val] : stored.fields)
        if (val.type == 6 && val.asDouble() >= 0 && val.asDouble() <= 1000000)
            prices[key] = val.asDouble();

    std::array<Proposal, 6> choices{{{false, 0, "minecraft:spruce_stairs", "minecraft:dark_oak_planks"},
                                     {false, 1, "minecraft:oak_stairs", "minecraft:spruce_planks"},
                                     {false, 2, "minecraft:stone_bricks", "minecraft:bricks"},
                                     {true, 0, "minecraft:oak_planks", "minecraft:oak_planks"},
                                     {true, 1, "minecraft:spruce_planks", "minecraft:dark_oak_planks"},
                                     {true, 2, "minecraft:stone", "minecraft:smooth_stone"}}};
    auto current = [&]() -> Proposal & {
        return choices.at(3 * mode->currentIndex() + std::max(0, table->currentRow() - 1));
    };
    auto scope = [&] {
        Box area = bounds;
        if (mode->currentIndex())
            area.hi.y = area.lo.y;
        return area;
    };
    Pattern original;
    std::array<Pattern, 3> models;
    std::array<Estimate, 4> reports;
    QStringList items;
    bool valid = false;
    auto refreshCosts = [&] {
        auto baseline = reports[0].cost(prices);
        auto number = [](double n) { return QString::number(n, 'f', 2); };
        target->setText(QString("30% saving target   ·   %1 units or less").arg(number(baseline * .7)));
        const auto &labels = shapes(mode->currentIndex());
        priceRows->setHorizontalHeaderLabels(QStringList{"Item", "Unit price", "Current"} + labels);
        for (int i = 0; i < 4; i++) {
            const auto &r = reports[i];
            qint64 count = 0;
            for (auto n : r.quantities)
                count += n;
            auto cost = r.cost(prices);
            auto text = i ? labels.at(i - 1) : QString("Current");
            text[0] = text[0].toUpper();
            QStringList cols{
                text,
                QString::number(count),
                QString::number(r.stacks),
                QString::number(r.careful),
                number(cost),
                i && baseline > 0 ? QString::number(100. * (cost - baseline) / baseline, 'f', 1) + "%" : "—"};
            for (int j = 0; j < cols.size(); j++) {
                auto cell = table->item(i, j);
                cell->setText(cols[j]);
                cell->setToolTip(QString("%1 blocks across %2 occupied layers").arg(r.blocks).arg(r.rows));
            }
            table->item(i, 5)->setForeground(
                i && baseline > 0 && cost <= baseline * .7 ? QBrush(QColor("#42b98d")) : QBrush{});
        }
    };
    auto refreshItems = [&] {
        QSet<QString> keys;
        for (auto &r : reports)
            for (auto key : r.quantities.keys())
                keys.insert(key);
        items = keys.values();
        items.sort();
        priceRows->setRowCount(0);
        priceRows->setRowCount(items.size());
        for (int i = 0; i < items.size(); i++) {
            auto key = items[i];
            priceRows->setItem(i, 0, new QTableWidgetItem(key));
            auto spin = named(new QDoubleSpinBox, key);
            spin->setRange(0, 1000000);
            spin->setValue(prices.value(key, 1.));
            spin->setKeyboardTracking(false);
            priceRows->setCellWidget(i, 1, spin);
            for (int j = 0; j < 4; j++)
                priceRows->setItem(i, j + 2,
                                   new QTableWidgetItem(QString::number(reports[j].quantities.value(key))));
            QObject::connect(spin, &QDoubleSpinBox::valueChanged, &d, [&, key](double n) {
                prices[key] = n;
                refreshCosts();
            });
        }
        refreshCosts();
    };

    auto select = [&] {
        auto i = table->currentRow();
        apply->setEnabled(false);
        main->setEnabled(i > 0);
        trim->setEnabled(i > 0 && !(mode->currentIndex() == 1 && i == 1));
        QSignalBlocker clearMain(main), clearTrim(trim);
        main->clear();
        trim->clear();
        silhouette->clear();
        if (!valid || i < 0)
            return;
        silhouette->setPixmap(profile(reports[0], reports[i]));
        auto &model = i ? models[i - 1] : original;
        image->setPixmap(stylePreview(editor.assets, model));
        if (i == 0) {
            change->setText("Choose one of the three options to edit its materials.");
            return;
        }
        auto &proposal = current();
        main->addItems(materials(proposal.stairs()));
        main->setCurrentText(proposal.main);
        trim->addItems(materials(false));
        trim->setCurrentText(proposal.trim);
        try {
            auto area = scope();
            checkScope(w, area, model);
            int removed = 0, added = 0, replaced = 0;
            for (const auto &[p, id] : original.blocks)
                removed += !model.blocks.contains(p);
            for (const auto &[p, id] : model.blocks) {
                auto before = original.blocks.find(p);
                if (before == original.blocks.end())
                    ++added;
                else if (before->second != id)
                    ++replaced;
            }
            auto newTop = area.lo.y + model.size.y - 1;
            change->setText(
                QString("Replace %1 at %2. New top at Y %3.\n%4 added   ·   %5 replaced   ·   %6 removed")
                    .arg(dims(area.size()), coords(area.lo))
                    .arg(newTop)
                    .arg(added)
                    .arg(replaced)
                    .arg(removed));
            apply->setEnabled(w.selection.has_value() && (added || replaced || removed));
        } catch (const std::exception &ex) {
            change->setText(ex.what());
        }
    };
    auto refresh = [&] {
        auto area = scope();
        valid = false;
        try {
            if (area.size().x < 3 || area.size().z < 3 || area.size().x > 160 || area.size().z > 160 ||
                area.volume() > 2000000)
                fail("Select a footprint from 3 × 3 to 160 × 160 for comparison.");
            original.copy(w, area);
            reports[0] = estimate(original);
            for (int i = 0; i < 3; i++) {
                models[i] = option(choices.at(3 * mode->currentIndex() + i), area.size());
                reports[i + 1] = estimate(models[i]);
            }
            refreshItems();
            status->setText(!w.selection ? "Preview only. Select the area to replace before applying."
                            : mode->currentIndex()
                                ? "Floor options replace the bottom layer only."
                                : "Roof options replace the entire selection and may extend above it.");
            valid = true;
        } catch (const std::exception &ex) {
            status->setText(ex.what());
            image->clear();
            change->clear();
            for (int i = 0; i < 4; i++)
                for (int j = 0; j < 6; j++)
                    table->item(i, j)->setText({});
        }
        select();
    };
    QObject::connect(mode, &QComboBox::currentIndexChanged, &d, refresh);
    QObject::connect(table, &QTableWidget::currentCellChanged, &d, select);
    QObject::connect(main, &QComboBox::currentTextChanged, &d, [&](QString text) {
        current().main = text;
        refresh();
    });
    QObject::connect(trim, &QComboBox::currentTextChanged, &d, [&](QString text) {
        current().trim = text;
        refresh();
    });
    QObject::connect(tabs, &QTabWidget::currentChanged, &d, [&](int i) {
        apply->setVisible(!i);
        status->setVisible(i <= 1);
    });
    QObject::connect(save, &QPushButton::clicked, &d, [&] {
        if (!valid) {
            errors->setText("Select a valid comparison footprint first.");
            return;
        }
        auto path = QFileDialog::getSaveFileName(&d, "Save design brief", "brief.json", "JSON (*.json)");
        if (path.isEmpty())
            return;
        auto s = scope().size();
        QJsonObject baseline;
        for (auto key : items)
            baseline[key] = QJsonObject{{"unit_price", prices.value(key, 1.)},
                                        {"count", reports[0].quantities.value(key)}};
        QJsonObject brief{{"dimensions_xyz", QJsonArray{s.x, s.y, s.z}},
                          {"items", baseline},
                          {"budget", reports[0].cost(prices) * .7},
                          {"flat_materials", QJsonArray::fromStringList(materials(false))},
                          {"stair_materials", QJsonArray::fromStringList(materials(true))},
                          {"instruction",
                           "Return only a JSON object following example. Choose roof gable or hip using "
                           "stair_materials, roof flat or floor plain, border or checker using "
                           "flat_materials. Trim must use flat_materials. Aim for 30% savings."},
                          {"example", description(current())}};
        auto bytes = QJsonDocument(brief).toJson();
        QSaveFile file(path);
        bool ok = file.open(QIODevice::WriteOnly) && file.write(bytes) == bytes.size() && file.commit();
        errors->setText(ok ? "Brief saved on this computer." : file.errorString());
    });
    QObject::connect(load, &QPushButton::clicked, &d, [&] {
        QFile file(QFileDialog::getOpenFileName(&d, "Load proposal", {}, "JSON (*.json)"));
        if (file.fileName().isEmpty())
            return;
        if (!file.open(QIODevice::ReadOnly) || file.size() > 4096) {
            errors->setText("Choose a readable JSON file up to 4 KiB.");
            return;
        }
        draft->setPlainText(QString::fromUtf8(file.read(4097)));
    });
    QObject::connect(inspect, &QPushButton::clicked, &d, [&] {
        try {
            auto proposal = parse(draft->toPlainText().toUtf8());
            choices.at(3 * proposal.floor + proposal.shape) = proposal;
            mode->setCurrentIndex(proposal.floor);
            table->setCurrentCell(proposal.shape + 1, 0);
            refresh();
            errors->clear();
            tabs->setCurrentIndex(0);
        } catch (const std::exception &ex) {
            errors->setText(ex.what());
        }
    });
    QObject::connect(apply, &QPushButton::clicked, &d, [&] {
        if (!valid || !w.selection || table->currentRow() < 1 || tabs->currentIndex() != 0)
            return;
        auto area = scope();
        auto &model = models[table->currentRow() - 1];
        auto rev = w.revision;
        editor.apply("Apply design option", [&] {
            checkScope(w, area, model);
            for (const auto &[p, id] : original.blocks)
                if (!model.blocks.contains(p))
                    w.put(area.lo + p, 0);
            model.stamp(w, area.lo);
            w.selection = Box(area.lo, area.lo + model.size - 1);
            for (auto [key, value] : prices.asKeyValueRange())
                stored[key] = Tag::dbl(value);
            if (!stored.fields.empty())
                w.extensions["UnitPrices"] = stored;
        });
        if (w.revision != rev)
            d.accept();
    });
    table->setCurrentCell(1, 0);
    draft->setPlainText(QString::fromUtf8(QJsonDocument(description(current())).toJson()));
    refresh();
    d.exec();
}
