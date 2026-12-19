#include "planning.h"
#include "details.h"
#include "editor.h"
#include "placement.h"

namespace {
const QJsonObject &itemData() {
    static const auto data = [] {
        QFile f(":/src/items.json");
        if (!f.open(QIODevice::ReadOnly))
            fail("Missing item registry");
        auto root = QJsonDocument::fromJson(f.readAll()).object();
        if (!root.value("aliases").isObject() || !root.value("stacks").isObject())
            fail("Invalid item registry");
        return root;
    }();
    return data;
}

QString displayName(QString id) {
    if (!id.startsWith("minecraft:"))
        return id;
    auto words = id.mid(10).split('_');
    for (auto &word : words)
        if (!word.isEmpty())
            word[0] = word.at(0).toUpper();
    return words.join(' ');
}

// Calculate once per distinct state. Identical item IDs from different block types
// (e.g. standing and wall signs) must share a stack.
void addMaterials(MaterialPlan &plan, Id id, qint64 count) {
    const auto full = base(nameOf(id));
    plan.blocks[full] += count;
    auto action = [&](const QString &text) { plan.actions[text] += count; };
    auto add = [&](const QString &item, int multiple = 1) {
        const auto key = "minecraft:" + item;
        plan.inventory[key] += count * multiple;
        if (!plan.sources.contains(key) || full == key)
            plan.sources.insert(key, id);
    };
    if (!stateProblem(id).isEmpty()) {
        action("Verify item for " + full);
        return;
    }
    const auto n = full.mid(10);
    const auto props = stateDefaults(id);
    // Assign the whole item to the placing cell so layer totals add up to the project.
    if (props.value("half") == "upper" || props.value("part") == "head")
        return;
    if (props.value("waterlogged") == "true")
        action("Waterlog after placement");
    if (n == "water" || n == "lava") {
        auto liquid = n == "water" ? "water" : "lava";
        action(
            QString(props.value("level") == "0" ? "Fill %1 source cells" : "Allow %1 to flow").arg(liquid));
        return;
    }
    if (n == "farmland" || n == "dirt_path") {
        add("dirt");
        action(n == "farmland" ? "Till dirt with a hoe" : "Make paths with a shovel");
        return;
    }
    if (n.startsWith("potted_")) {
        add("flower_pot");
        auto plant = n.mid(7);
        if (plant.endsWith("azalea_bush"))
            plant.chop(5);
        add(plant);
        return;
    }
    if (n.endsWith("candle_cake")) {
        add("cake");
        add(n.chopped(5));
        return;
    }
    if (n.endsWith("_cauldron"))
        action("Fill cauldrons with " + n.chopped(9).replace('_', ' '));
    if (n == "attached_melon_stem" || n == "attached_pumpkin_stem") {
        add(n == "attached_melon_stem" ? "melon_seeds" : "pumpkin_seeds");
        return;
    }
    if (n == "bamboo_sapling") {
        add("bamboo");
        return;
    }
    static const auto aliases = itemData().value("aliases").toObject();
    auto item = aliases.value(n).toString(n);
    if (item == "air") {
        action("Check placement method for " + displayName(full));
        return;
    }
    int multiple = props.value("type") == "double" && n.endsWith("_slab") ? 2 : 1;
    for (auto field : {"candles", "pickles", "eggs", "layers", "flower_amount", "segment_amount"})
        if (props.contains(field))
            multiple = props.value(field).toInt();
    add(item, multiple);
}

Pos facing(const QString &dir) {
    if (dir == "west")
        return {-1, 0, 0};
    if (dir == "east")
        return {1, 0, 0};
    return {0, 0, dir == "south" ? 1 : -1};
}

struct Rule {
    QString problem;
    Pos offset{};
    QString type, pairKey;
    Props expected;
    QString support;
    enum Requirement { Block, Center, Face, Solid, Rigid, Wire, NonAir } requiresSupport = Block;
    bool doorBase = false, decay = false;
    Pos rise{};
};

Rule ruleFor(Id id, bool statesOnly) {
    Rule r;
    r.problem = stateProblem(id);
    if (!r.problem.isEmpty() || statesOnly)
        return r;
    const auto n = base(nameOf(id)).mid(10);
    const auto props = stateDefaults(id);
    auto half = props.value("half");
    if (props.value("type") == "left" || props.value("type") == "right") {
        const bool left = props.value("type") == "left";
        const Pos front = facing(props.value("facing"));
        r.offset = Pos(-front.z, 0, front.x) * (left ? 1 : -1);
        r.pairKey = "type";
        r.expected["type"] = left ? "right" : "left";
        r.expected["facing"] = props.value("facing");
    } else if (props.contains("part")) {
        bool foot = props.value("part") == "foot";
        r.offset = facing(props.value("facing")) * (foot ? 1 : -1);
        r.pairKey = "part";
        r.expected["part"] = foot ? "head" : "foot";
        r.expected["facing"] = props.value("facing");
    } else if (half == "upper" ||
               (half == "lower" && (n != "pitcher_crop" || props.value("age").toInt() >= 3))) {
        r.offset = {0, half == "lower" ? 1 : -1, 0};
        r.pairKey = "half";
        r.expected["half"] = half == "lower" ? "upper" : "lower";
        if (n.endsWith("_door")) {
            r.doorBase = half == "lower";
            for (auto key : {"facing", "hinge", "open", "powered"})
                r.expected[key] = props.value(key);
        }
    } else if (n.endsWith("_leaves")) {
        r.decay = props.value("persistent") == "false";
    } else if (n.endsWith("lantern") && props.contains("hanging")) {
        bool hanging = props.value("hanging") == "true";
        r.requiresSupport = Rule::Center;
        r.offset = {0, hanging ? 1 : -1, 0};
        r.support =
            hanging ? "Missing support above hanging lantern" : "Missing support below standing lantern";
    } else if (n.endsWith("wall_torch") || n == "ladder" || n.endsWith("_wall_sign") ||
               n.endsWith("_wall_banner")) {
        r.offset = -facing(props.value("facing"));
        r.requiresSupport = n == "ladder" || n.endsWith("wall_torch") ? Rule::Face : Rule::Solid;
        r.support = "Missing support behind block";
    } else if ((n.endsWith("_sign") && !n.endsWith("_hanging_sign")) || n.endsWith("_banner")) {
        r.offset = dirs[3];
        r.requiresSupport = Rule::Solid;
        r.support = "Needs a solid block below";
    } else if (n == "rail" || n.endsWith("_rail")) {
        r.offset = dirs[3];
        r.requiresSupport = Rule::Rigid;
        r.support = "Rail needs rigid support below";
        const auto shape = props.value("shape");
        if (shape.startsWith("ascending_"))
            r.rise = facing(shape.mid(10));
    } else if (n == "redstone_wire") {
        r.offset = dirs[3];
        r.requiresSupport = Rule::Wire;
        r.support = "Redstone wire needs a sturdy top face or hopper below";
    } else if (n.endsWith("_carpet")) {
        r.offset = dirs[3];
        r.requiresSupport = Rule::NonAir;
        r.support = "Carpet needs a non-air block below";
    } else if (n.endsWith("torch") || n == "sand" || n == "red_sand" || n == "gravel" ||
               n.endsWith("_concrete_powder") || n == "anvil" || n.endsWith("_anvil")) {
        r.offset = {0, -1, 0};
        r.requiresSupport = n.endsWith("torch") ? Rule::Center : Rule::Block;
        r.support = "Missing support below block";
    }
    if (!r.pairKey.isEmpty())
        r.type = base(nameOf(id));
    return r;
}

QString neighborIssue(const Rule &r, Id other) {
    if (r.pairKey.isEmpty()) {
        if (!other)
            return r.support;
        switch (r.requiresSupport) {
        case Rule::Center:
            return supportsCenter(other, r.offset.y == 1) ? QString{} : r.support;
        case Rule::Face:
            return supportsFace(other, -r.offset) ? QString{} : r.support;
        case Rule::Solid:
            return solidSupport(other) ? QString{} : r.support;
        case Rule::Rigid:
            return rigidTop(other) ? QString{} : r.support;
        case Rule::Wire:
            return supportsFace(other, dirs[2]) || base(nameOf(other)) == "minecraft:hopper" ? QString{}
                                                                                             : r.support;
        case Rule::NonAir:
            return {};
        case Rule::Block:
            auto name = base(nameOf(other));
            return name == "minecraft:water" || name == "minecraft:lava" ? r.support : QString{};
        }
    }
    const auto part = r.expected.value(r.pairKey);
    if (base(nameOf(other)) != r.type)
        return "Missing matching " + part + " block";
    const auto actual = stateDefaults(other);
    for (auto [key, value] : r.expected.asKeyValueRange())
        if (actual.value(key) != value)
            return "Expected " + key + "=" + value + " on matching block";
    return {};
}

// Check the leaf distance after neighbor updates, rather than trusting a
// possibly stale distance in an imported state. Only face neighbors count.
struct Canopy {
    enum Kind : uchar { Other, Leaf, Log };
    struct Reach {
        int nearest = 7, noLogWithin = 0;
    };
    const SupportLookup &read;
    Map<Reach> explored;
    QHash<Id, Kind> kinds;
    explicit Canopy(const SupportLookup &read) : read(read) {}

    Kind kind(Id id) {
        if (!id)
            return Other;
        if (auto it = kinds.constFind(id); it != kinds.cend())
            return it.value();
        const auto key = base(nameOf(id)), path = key.mid(10);
        Kind result = Other;
        if (key.startsWith("minecraft:") && blockRegistry().contains(path)) {
            if (path.endsWith("_leaves"))
                result = Leaf;
            // Java 26.3 #logs includes stripped logs, wood, nether stems and hyphae.
            if (path.endsWith("_log") || path.endsWith("_wood") || path.endsWith("_hyphae") ||
                path.endsWith("crimson_stem") || path.endsWith("warped_stem"))
                result = Log;
        }
        kinds.insert(id, result);
        return result;
    }

    int distance(Pos p, int remaining = 6) {
        auto &seen = explored[p];
        if (seen.nearest <= remaining)
            return seen.nearest;
        if (seen.noLogWithin >= remaining)
            return 7;
        for (Pos dir : dirs) {
            auto next = p + dir;
            auto type = kind(read(next));
            if (type == Log)
                return seen.nearest = 1;
            if (type == Leaf && remaining > 1) {
                int d = distance(next, remaining - 1);
                if (d < remaining)
                    return seen.nearest = d + 1;
            }
        }
        seen.noLogWithin = remaining;
        return 7;
    }
};
} // namespace

QString stateProblem(Id id) {
    return stateProblem(nameOf(id));
}

QString stateProblem(const QString &name) {
    const auto key = base(name);
    if (!key.startsWith("minecraft:"))
        return "Custom block. Verify the target mod is installed";
    if (!blockRegistry().contains(key.mid(10)))
        return "Unknown block in Java 26.3";
    const auto options = blockRegistry().value(key.mid(10)).toObject();
    const auto props = properties(name);
    for (auto [k, v] : props.asKeyValueRange()) {
        if (!options.contains(k))
            return "Unknown property " + k;
        if (!options.value(k).toArray().contains(v))
            return "Invalid value for " + k + " = " + v;
    }
    return {};
}

int stackLimit(QString item) {
    static const auto stacks = itemData().value("stacks").toObject();
    return stacks.value(item.mid(10)).toInt(64);
}

MaterialPlan planMaterials(const QHash<Id, qint64> &counts) {
    MaterialPlan plan;
    for (auto [id, count] : counts.asKeyValueRange())
        addMaterials(plan, id, count);
    return plan;
}

MaterialPlan planMaterials(const World &w, Box area) {
    QHash<Id, qint64> counts;
    w.visit(area, [&](Pos, Id id) { counts[id]++; });
    return planMaterials(counts);
}

BuildReport checkBuild(const World &w, Box area, bool statesOnly, CheckScope scope,
                       const SupportLookup &context, qint64 skip) {
    BuildReport report;
    const bool standalone = scope == CheckScope::Standalone;
    const SupportLookup read = [&](Pos p) -> Id {
        if (standalone)
            return area.has(p) ? w.get(p) : 0;
        return context ? context(p) : w.get(p);
    };
    Canopy canopy(read);
    QHash<Id, Rule> rules;
    w.visit(area, [&](Pos p, Id id) {
        auto it = rules.constFind(id);
        if (it == rules.cend())
            it = rules.insert(id, ruleFor(id, statesOnly));
        report.checked++;
        const auto &r = it.value();
        auto problem = r.problem;
        std::optional<Pos> excluded;
        if (r.decay && canopy.distance(p) > 6)
            problem = "Decay risk. No log within six steps through leaves";
        if (r.offset != Pos(0)) {
            const auto neighbor = p + r.offset;
            problem = neighborIssue(r, read(neighbor));
            if (!problem.isEmpty() && standalone && !area.has(neighbor) &&
                neighborIssue(r, w.get(neighbor)).isEmpty())
                excluded = neighbor;
        }
        if (r.doorBase && problem.isEmpty()) {
            const Pos below = p + dirs[3];
            if (!supportsFace(read(below), dirs[2])) {
                problem = "Door needs a sturdy top face below";
                if (standalone && !area.has(below) && supportsFace(w.get(below), dirs[2]))
                    excluded = below;
            }
        }
        if (r.rise != Pos(0) && problem.isEmpty()) {
            const auto upper = p + r.rise;
            if (!rigidTop(read(upper))) {
                problem = "Ascending rail needs rigid support at the raised end";
                if (standalone && !area.has(upper) && rigidTop(w.get(upper)))
                    excluded = upper;
            }
        }
        if (!problem.isEmpty()) {
            if (excluded)
                problem += " · Outside area at " + coords(*excluded, ", ");
            if (report.count++ >= skip && report.issues.size() < 500)
                report.issues.append({p, id, problem, r.decay, excluded});
        }
    });
    std::sort(report.issues.begin(), report.issues.end(), [](const BuildIssue &a, const BuildIssue &b) {
        return std::tie(a.pos.y, a.pos.z, a.pos.x) < std::tie(b.pos.y, b.pos.z, b.pos.x);
    });
    return report;
}

namespace {
QString number(qint64 n) {
    return QLocale(QLocale::English).toString(n);
}
QString amount(qint64 n, QString noun) {
    return number(n) + " " + noun + (n == 1 ? "" : "s");
}
QPushButton *planButton(QString text, bool primary = false) {
    auto b = new QPushButton(text);
    b->setCursor(Qt::PointingHandCursor);
    b->setAutoDefault(false);
    if (primary)
        b->setObjectName("export");
    return b;
}

struct PlanDialog : QDialog {
    QHBoxLayout *top = new QHBoxLayout, *bottom = new QHBoxLayout;
    QComboBox *scope = new QComboBox;
    QLabel *summary = new QLabel, *note = new QLabel, *empty = new QLabel;
    QTableWidget *table = new QTableWidget;
    QList<Box> areas;
    Box area() const { return areas.at(scope->currentIndex()); }

    PlanDialog(Editor &e, QString name, QString title) : QDialog(&e) {
        setObjectName(name + "Dialog");
        setWindowTitle(title);
        resize(690, 570);
        auto layout = new QVBoxLayout(this);
        layout->setContentsMargins(18, 18, 18, 18);
        layout->setSpacing(12);
        layout->addLayout(top);
        scope->setObjectName(name + "Scope");
        if (e.w.selection) {
            scope->addItem("Selection");
            areas.append(*e.w.selection);
        }
        auto bounds = e.w.bounds();
        scope->addItem("Whole project");
        areas.append(bounds);
        auto axis = e.v->planeAxis;
        bounds.lo[axis] = bounds.hi[axis] = e.v->depth();
        scope->addItem(QString("Current layer  ·  %1 = %2").arg(QString("XYZ").at(axis)).arg(e.v->depth()));
        areas.append(bounds);
        top->addWidget(scope);
        top->addStretch();
        top->addWidget(summary);
        summary->setObjectName("heading");
        layout->addWidget(table, 1);
        table->setObjectName(name + "Table");
        table->verticalHeader()->hide();
        table->verticalHeader()->setDefaultSectionSize(34);
        table->setShowGrid(false);
        table->setIconSize(QSize(26, 26));
        table->setSelectionBehavior(QAbstractItemView::SelectRows);
        table->setSelectionMode(QAbstractItemView::SingleSelection);
        table->setEditTriggers(QAbstractItemView::NoEditTriggers);
        table->horizontalHeader()->setDefaultAlignment(Qt::AlignLeft | Qt::AlignVCenter);
        table->horizontalHeader()->setSectionResizeMode(QHeaderView::ResizeToContents);
        table->setStyleSheet("QTableWidget::item{padding:3px 7px;}");
        layout->addWidget(empty, 1);
        empty->setAlignment(Qt::AlignCenter);
        empty->setObjectName("heading");
        note->setObjectName("tiny");
        note->setWordWrap(true);
        layout->addWidget(note);
        layout->addLayout(bottom);
        auto close = planButton(name == "exportChecks" ? "Cancel" : "Close");
        connect(close, &QPushButton::clicked, this, &QDialog::reject);
        bottom->addStretch();
        bottom->addWidget(close);
    }

    void resetTable(QStringList headers, int rows, int stretch, QString message) {
        table->clear();
        table->setColumnCount(headers.size());
        table->setHorizontalHeaderLabels(headers);
        table->setRowCount(rows);
        auto head = table->horizontalHeader();
        head->setSectionResizeMode(QHeaderView::ResizeToContents);
        head->setSectionResizeMode(stretch, QHeaderView::Stretch);
        table->setVisible(rows > 0);
        empty->setText(message);
        empty->setVisible(!rows);
    }

    QTableWidgetItem *cell(int row, int col, QString value) {
        auto item = new QTableWidgetItem(value);
        item->setToolTip(value);
        table->setItem(row, col, item);
        return item;
    }
};

enum ListMode { Inventory, Placed, Actions };

void exportList(QDialog &parent, QByteArray csv, QString name) {
    auto path = QFileDialog::getSaveFileName(&parent, "Export CSV", name + ".csv", "CSV (*.csv)");
    if (path.isEmpty())
        return;
    QSaveFile f(path);
    if (!f.open(QIODevice::WriteOnly) || f.write(csv) != csv.size() || !f.commit())
        QMessageBox::warning(&parent, "Strata", f.errorString());
}
} // namespace

void showPlanMaterials(Editor &e) {
    PlanDialog d(e, "materials", "Material list");
    auto mode = new QComboBox;
    mode->setObjectName("materialsMode");
    mode->addItems({"Inventory estimate", "Placed blocks", "Actions"});
    d.top->insertWidget(0, mode);
    auto pick = planButton("Use block");
    auto save = planButton("Export CSV…", true);
    d.bottom->insertWidget(0, pick);
    d.bottom->addWidget(save);

    MaterialPlan plan;
    QByteArray csv;
    auto render = [&] {
        auto view = mode->currentIndex();
        const auto &list = view == Inventory ? plan.inventory : view == Placed ? plan.blocks : plan.actions;
        auto keys = list.keys();
        std::stable_sort(keys.begin(), keys.end(),
                         [&](const QString &a, const QString &b) { return list.value(a) > list.value(b); });
        if (view == Inventory) {
            d.resetTable({"Item", "Quantity", "Stack size", "Full stacks + extra", "Slots"}, keys.size(), 0,
                         "No estimated items here. Check Actions for special blocks.");
            csv = "item,count,stack_size,full_stacks,remainder,slots\n";
            d.note->setText(
                "Estimated placement items for Java 26.3. Pairs count on the lower or foot block. "
                "Check Actions for fluids, soil and unresolved items. Double-click to use a source block.");
        } else if (view == Placed) {
            d.resetTable({"Block", "Count", "Stacks of 64 + extra"}, keys.size(), 0,
                         "No blocks in this area");
            csv = "block,count,stacks_of_64\n";
            d.note->setText(
                "Counts occupied cells, combining all states of each block. Double-click to use a block.");
        } else {
            d.resetTable({"Action", "Affected cells"}, keys.size(), 0,
                         "No special actions listed for this area");
            csv = "action,affected_cells\n";
            d.note->setText("Counts refer to affected cells. Buckets and tools can be reused.");
        }
        qint64 total = 0, spaces = 0;
        for (int i = 0; i < keys.size(); ++i) {
            const auto &key = keys.at(i);
            qint64 n = list.value(key);
            total += n;
            d.cell(i, 1, number(n));
            if (view == Actions) {
                d.cell(i, 0, key);
                csv += "\"" + key.toUtf8().replace("\"", "\"\"") + "\"," + QByteArray::number(n) + "\n";
                continue;
            }
            Id source = view == Placed ? block(key) : plan.sources.value(key);
            auto first = d.cell(i, 0, displayName(key));
            first->setIcon(e.assets.icon(source));
            first->setToolTip(key);
            first->setData(Qt::UserRole, source);
            int size = view == Inventory ? stackLimit(key) : 64;
            qint64 required = (n + size - 1) / size;
            spaces += required;
            csv += key.toUtf8() + "," + QByteArray::number(n) + ",";
            if (view == Inventory) {
                d.cell(i, 2, number(size));
                d.cell(i, 4, number(required));
                csv += QByteArray::number(size) + "," + QByteArray::number(n / size) + "," +
                       QByteArray::number(n % size) + ",";
            }
            d.cell(i, view == Inventory ? 3 : 2, number(n / size) + " + " + number(n % size));
            csv += QByteArray::number(required) + "\n";
        }
        d.summary->setText(view == Inventory ? amount(spaces, "slot")
                           : view == Placed  ? amount(total, "block")
                                             : amount(keys.size(), "action"));
        pick->setVisible(view != Actions);
        pick->setEnabled(false);
        save->setEnabled(!keys.empty());
    };
    auto refresh = [&] {
        if (siteContext(e.w)) {
            World package;
            siteChanges(e.w, d.area(), &package);
            plan = planMaterials(package, d.area());
        } else
            plan = planMaterials(e.w, d.area());
        render();
    };
    QObject::connect(d.scope, &QComboBox::currentIndexChanged, &d, refresh);
    QObject::connect(mode, &QComboBox::currentIndexChanged, &d, render);
    QObject::connect(d.table, &QTableWidget::currentCellChanged, &d,
                     [&](int row) { pick->setEnabled(row >= 0); });
    auto use = [&] {
        auto item = d.table->item(d.table->currentRow(), 0);
        if (!item || mode->currentIndex() == Actions)
            return;
        e.use(Id(item->data(Qt::UserRole).toUInt()));
        d.accept();
    };
    QObject::connect(pick, &QPushButton::clicked, &d, use);
    QObject::connect(d.table, &QTableWidget::cellActivated, &d, use);
    QObject::connect(save, &QPushButton::clicked, &d, [&] {
        exportList(d, csv, QStringList{"inventory", "materials", "actions"}.at(mode->currentIndex()));
    });
    refresh();
    d.exec();
}

namespace {
bool reviewBuild(Editor &e, std::optional<Box> exportArea) {
    BuildReport report;
    if (exportArea) {
        report = checkBuild(e.w, *exportArea, false, CheckScope::Standalone);
        if (!report.count)
            return true;
    }

    PlanDialog d(e, exportArea ? "exportChecks" : "checks", exportArea ? "Review export" : "Build checks");
    d.resize(860, 560);
    auto standalone = new QCheckBox("Standalone");
    standalone->setObjectName("standaloneChecks");
    standalone->setChecked(exportArea.has_value());
    standalone->setToolTip("Treat blocks outside this area as air, as in a standalone export.");
    d.top->insertWidget(1, standalone);
    auto proceed = planButton("Export anyway");
    proceed->setObjectName("exportAnyway");
    if (exportArea) {
        d.scope->hide();
        standalone->hide();
        auto region = new QLabel("Standalone export  ·  " + coords(exportArea->lo, ", ") + "  to  " +
                                 coords(exportArea->hi, ", "));
        d.top->insertWidget(0, region);
    }
    auto jump = planButton("Go to block");
    jump->setObjectName("jumpToIssue");
    jump->setIcon(icon("focus"));
    auto expand = planButton("Extend selection");
    expand->setObjectName("extendCheckedSelection");
    expand->setToolTip("Close this review and extend the selection to include the missing neighbor.");
    auto persist = planButton({});
    persist->setObjectName("persistLeaves");
    persist->setToolTip("Set persistent=true on all leaves flagged on this page. You can undo this edit.");
    auto previous = planButton("Previous");
    auto next = planButton("Next");
    previous->setObjectName("previousIssues");
    next->setObjectName("nextIssues");
    d.bottom->insertWidget(0, jump);
    d.bottom->insertWidget(1, expand);
    d.bottom->insertWidget(2, persist);
    d.bottom->insertWidget(3, previous);
    d.bottom->insertWidget(4, next);
    d.bottom->addWidget(proceed);
    proceed->setVisible(exportArea.has_value());

    auto area = [&] { return exportArea ? *exportArea : d.area(); };
    auto selected = [&]() -> const BuildIssue * {
        auto row = d.table->currentRow();
        return row < 0 || row >= report.issues.size() ? nullptr : &report.issues.at(row);
    };
    qint64 skip = 0;
    auto details = [&] {
        auto issue = selected();
        jump->setEnabled(issue);
        expand->setVisible(issue && issue->excludedNeighbor && e.w.selection == area());
        QString message;
        if (issue)
            message = issue->reason + "\n";
        message += standalone->isChecked() ? "Only blocks in the area count toward supports and pairs. "
                                           : "Supports and pairs can be outside the area. ";
        message += "Checks Java 26.3 states, pairs, common supports and leaf decay after neighbor updates. "
                   "Other game behavior can differ.";
        if (exportArea && report.count)
            message += " Flagged blocks may break, change or prevent import.";
        d.note->setTextFormat(Qt::PlainText);
        d.note->setText(message);
    };
    auto render = [&] {
        QString summary = number(report.checked) + " checked  ·  " + number(report.count) + " flagged";
        bool paged = report.count > report.issues.size();
        if (paged)
            summary += "  ·  Showing " + number(skip + 1) + "–" + number(skip + report.issues.size());
        d.summary->setText(summary);
        previous->setVisible(paged);
        next->setVisible(paged);
        previous->setEnabled(skip > 0);
        next->setEnabled(skip + report.issues.size() < report.count);
        proceed->setText(report.count ? "Export anyway" : "Export");
        const QSignalBlocker blocker(d.table);
        d.resetTable({"Block", "X, Y, Z", "Issue"}, report.issues.size(), 2,
                     report.checked ? "No issues found by these checks" : "No blocks in this area");
        int leaves = 0;
        for (int i = 0; i < report.issues.size(); ++i) {
            const auto &issue = report.issues.at(i);
            leaves += issue.decay;
            auto cell = d.cell(i, 0, pretty(issue.id));
            cell->setIcon(e.assets.icon(issue.id));
            cell->setToolTip(nameOf(issue.id));
            d.cell(i, 1, coords(issue.pos, ", "));
            d.cell(i, 2, issue.reason);
        }
        persist->setVisible(leaves > 0);
        persist->setText(leaves == 1 ? "Make 1 leaf persistent"
                                     : "Make " + number(leaves) + " leaves persistent");
        if (!report.issues.empty())
            d.table->setCurrentCell(0, 0);
        details();
    };
    auto refresh = [&](qint64 offset) {
        skip = offset;
        const auto scope = standalone->isChecked() ? CheckScope::Standalone : CheckScope::Contextual;
        auto survey = siteContext(e.w);
        report = checkBuild(
            e.w, area(), false, scope, [&](Pos p) { return siteBlock(e.w, survey.get(), p); }, skip);
        render();
    };
    auto restart = [&] { refresh(0); };
    auto go = [&] {
        auto issue = selected();
        if (!issue)
            return;
        Pos p = issue->pos;
        d.reject();
        if (e.v->cut && e.v->planeOrigin.y < p.y)
            e.v->layer(p.y, true);
        e.setSelection(Box(p, p));
        e.v->fit(false);
    };
    QObject::connect(d.scope, &QComboBox::currentIndexChanged, &d, restart);
    QObject::connect(standalone, &QCheckBox::toggled, &d, restart);
    QObject::connect(previous, &QPushButton::clicked, &d, [&] { refresh(skip - 500); });
    QObject::connect(next, &QPushButton::clicked, &d, [&] { refresh(skip + report.issues.size()); });
    QObject::connect(jump, &QPushButton::clicked, &d, go);
    QObject::connect(d.table, &QTableWidget::cellActivated, &d, go);
    QObject::connect(d.table, &QTableWidget::currentCellChanged, &d, details);
    QObject::connect(expand, &QPushButton::clicked, &d, [&] {
        auto issue = selected();
        if (!issue || !issue->excludedNeighbor)
            return;
        auto bigger = area();
        bigger.add(*issue->excludedNeighbor);
        d.reject();
        e.setSelection(bigger);
        e.v->fit(false);
        e.notify("Selection extended. Review the new area before export.");
    });
    QObject::connect(persist, &QPushButton::clicked, &d, [&] {
        e.apply("Make leaves persistent", [&] {
            for (const auto &issue : std::as_const(report.issues)) {
                if (!issue.decay || e.w.get(issue.pos) != issue.id)
                    continue;
                const auto &name = nameOf(issue.id);
                auto props = properties(name);
                props["persistent"] = "true";
                e.w.put(issue.pos, block(state(name, props)));
            }
        });
        restart();
    });
    QObject::connect(proceed, &QPushButton::clicked, &d, &QDialog::accept);
    if (exportArea)
        render();
    else
        restart();
    return d.exec() == QDialog::Accepted;
}
} // namespace

void showBuildChecks(Editor &e) {
    reviewBuild(e, {});
}

bool confirmExportStates(Editor &e, Box area) {
    return reviewBuild(e, area);
}

bool supportsEntity(const Tag &object, Id id) {
    if (object.text("id").section(':', -1) == "armor_stand")
        return id != 0;
    if (solidSupport(id))
        return true;
    // Java accepts a diode as backing for a horizontal frame or painting.
    auto name = base(nameOf(id));
    return !entityNormal(object).y && (name == "minecraft:repeater" || name == "minecraft:comparator");
}

void validateSurveySupports(const World &baseline, const World &proposed, const QList<Box> &protectedAreas,
                            const SiteEditScope *edit) {
    const auto *transaction = edit && proposed.active ? &*proposed.active : nullptr;
    SupportLookup original = [&](Pos p) { return baseline.get(p); };
    SupportLookup before = [&](Pos p) {
        if (!transaction)
            return baseline.get(p);
        auto it = transaction->changes.find(section(p));
        auto id = it == transaction->changes.end() ? proposed.get(p)
                  : it->second                     ? it->second->cells[offset(p)]
                                                   : Id{};
        return id || transaction->intent.clears(p) ? id : baseline.get(p);
    };
    SupportLookup after = [&](Pos p) {
        auto id = proposed.get(p);
        return id || proposed.intent.clears(p) ? id : baseline.get(p);
    };
    auto reject = [&](Pos detail, Pos cause, QString problem, bool object = false) {
        bool locked = std::ranges::any_of(protectedAreas, [&](Box b) { return b.has(detail); });
        auto label = object ? "object" : "block";
        throw SupportFailure(
            detail, cause,
            QString("%1 site %2 at %3. %4 Edit at %5. Keep the support or revise the detail first.")
                .arg(locked ? "Protected" : "Retained", label, coords(detail, ", "), problem,
                     coords(cause, ", ")));
    };

    auto checkObject = [&](const Tag &obj, bool surveyed) {
        auto p = entityCell(obj), support = entitySupport(obj);
        if (!p || !support)
            return;
        bool stand = obj.text("id").section(':', -1) == "armor_stand";
        entityFootprint(obj).each([&](Pos cell) {
            if (stand && cell != *p)
                return;
            Pos q = *support + (cell - *p);
            if (edit && surveyed && !edit->sections.contains(section(q)))
                return;
            if (!supportsEntity(obj, after(q)) &&
                (!surveyed || supportsEntity(obj, original(q)) || supportsEntity(obj, before(q))))
                reject(*p, q, obj.text("id") + " needs support.", true);
        });
    };
    if (edit) {
        for (auto object : edit->retainedObjects)
            checkObject(*object, true);
    } else {
        for (const auto &obj : baseline.entities.list)
            checkObject(obj, true);
    }
    for (const auto &obj : proposed.entities.list)
        checkObject(obj, false);

    Canopy site(original), previous(before), next(after);
    QHash<Id, Rule> rules;
    auto inspect = [&](Pos p, Id id) {
        auto it = rules.constFind(id);
        if (it == rules.cend())
            it = rules.insert(id, ruleFor(id, false));
        const auto &r = it.value();
        if ((!r.decay && r.offset == Pos(0)) || after(p) != id)
            return;
        auto check = [&](const SupportLookup &read, Canopy &canopy) {
            if (r.decay && canopy.distance(p) <= 6 && next.distance(p) > 6) {
                // Follow a previously viable leaf path to identify the lost
                // link, which may be several cells away from the affected leaf.
                auto q = p;
                for (int steps = 6; steps > 0; --steps) {
                    for (auto dir : dirs) {
                        auto neighbor = q + dir;
                        auto kind = canopy.kind(read(neighbor));
                        if (kind == Canopy::Log || (kind == Canopy::Leaf && steps > 1 &&
                                                    canopy.distance(neighbor, steps - 1) < steps)) {
                            q = neighbor;
                            break;
                        }
                    }
                    if (canopy.kind(read(q)) != next.kind(after(q)))
                        break;
                }
                reject(p, q, "The last log supporting these leaves would be lost.");
            }
            if (r.offset != Pos(0)) {
                auto other = p + r.offset;
                auto was = read(other), now = after(other);
                if (was != now && neighborIssue(r, was).isEmpty()) {
                    auto issue = neighborIssue(r, now);
                    if (!issue.isEmpty())
                        reject(p, other, issue + ".");
                }
            }
            auto below = p + dirs[3];
            if (r.doorBase && supportsFace(read(below), dirs[2]) && !supportsFace(after(below), dirs[2]))
                reject(p, below, "Door would lose its floor support.");
            auto upper = p + r.rise;
            if (r.rise != Pos(0) && rigidTop(read(upper)) && !rigidTop(after(upper)))
                reject(p, upper, "Ascending rail would lose support at the raised end.");
        };
        // A pre-existing broken decoration does not block unrelated work.
        if (original(p) == id)
            check(original, site);
        if (transaction && before(p) == id)
            check(before, previous);
    };
    if (!edit) {
        baseline.visit(baseline.bounds(), inspect);
        return;
    }
    // A six-step canopy dependency can cross at most one section boundary
    // on each axis. Include diagonals and both sides of selection boundaries.
    Set nearby;
    for (auto key : edit->sections)
        Box(key - 1, key + 1).each([&](Pos p) { nearby.insert(p); });
    for (auto key : nearby) {
        auto visit = [&](const World &world) {
            auto at = world.chunks.find(key);
            if (at == world.chunks.end())
                return;
            const auto &chunk = *at->second;
            for (int i = 0; i < 4096; ++i)
                if (auto id = chunk.cells[i])
                    inspect(key * 16 + local(i), id);
        };
        visit(baseline);
        visit(proposed);
    }
}
