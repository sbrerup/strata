#include "parts.h"
#include "details.h"
#include "radial.h"
#include "editor.h"
#include "placement.h"

namespace {
std::pair<int, int> axes(int axis) {
    return {axis == 0 ? 1 : 0, axis == 2 ? 1 : 2};
}
Pos turnPos(Pos p, const RadialOptions &o, int turns) {
    auto [a, b] = axes(o.axis);
    auto delta = p * 2 - o.pivotTwice;
    for (int i = 0; i < turns; ++i) {
        std::swap(delta[a], delta[b]);
        delta[a] = -delta[a];
    }
    return (delta + o.pivotTwice) / 2;
}

Id turnState(Id id, int axis, int turns) {
    if (axis == 1) {
        while (turns--)
            id = transformState(id, Transform::Rotate);
        return id;
    }
    auto name = base(nameOf(id));
    const auto props = stateDefaults(id);
    auto unsupported = [&] {
        fail(pretty(id) + " cannot be rotated vertically. Use full blocks or logs, or choose the XZ plane.");
    };
    if (!name.startsWith("minecraft:") || !blockRegistry().contains(name.mid(10)))
        unsupported();
    if (props.isEmpty() && supportsCenter(id, false) && supportsCenter(id, true))
        return id;
    if (props.size() != 1 || !props.contains("axis"))
        unsupported();
    auto [a, b] = axes(axis);
    static const QStringList names{"x", "y", "z"};
    int dir = names.indexOf(props.value("axis"));
    if (dir < 0)
        unsupported();
    if (!(turns % 2) || dir == axis)
        return id;
    auto target = names[dir == a ? b : a];
    if (!stateOptions(id).value("axis").toArray().contains(target))
        unsupported();
    return block(state(name, {{"axis", target}}));
}
bool sameState(Id a, Id b) {
    return a == b || (base(nameOf(a)) == base(nameOf(b)) && stateDefaults(a) == stateDefaults(b));
}
} // namespace

RadialPlan radialPlan(const World &w, const RadialOptions &o) {
    if (!o.source.valid() || !legal(o.source.lo) || !legal(o.source.hi) || o.axis < 0 || o.axis > 2 ||
        (o.total != 2 && o.total != 4) || !legal(o.pivotTwice / 2))
        fail("Invalid selection or rotation settings");
    auto [a, b] = axes(o.axis);
    if (o.total == 4 && ((o.pivotTwice[a] ^ o.pivotTwice[b]) & 1))
        fail("For quarter turns, use two whole coordinates or two half coordinates.");
    RadialPlan plan;
    plan.extent = o.source;
    QHash<quint32, Id> states;
    auto rotated = [&](Id id, int turns) {
        if (!turns)
            return id;
        const auto key = (quint32(id) << 2) | turns;
        if (!states.contains(key))
            states.insert(key, turnState(id, o.axis, turns));
        return states.value(key);
    };
    int step = 4 / o.total;
    auto objects = captureEntities(w, o.source);
    auto coverage = w.intent.clipped(o.source, -o.source.lo);
    if (o.axis != 1 && (!objects.list.empty() || !coverage.empty() || o.linked))
        fail("Use the XZ plane to copy entities, clear cells or linked regions.");
    if (o.linked) {
        plan.source = o.sourceIndex >= 0 ? o.sourceIndex : sourcePart(w, o.source);
        if (plan.source >= w.parts.size() || (plan.source >= 0 && w.parts.at(plan.source).source != o.source))
            fail("Choose a part matching the radial source.");
        if (plan.source >= 0)
            plan.linked = w.parts.at(plan.source);
        else
            plan.linked = Part{"Radial " + QString::number(w.parts.size() + 1), o.source, {}};
    }
    if (o.linked || !objects.list.empty() || !coverage.empty()) {
        auto size = o.source.size();
        for (int turn = 1; turn <= 3; ++turn) {
            coverage.transform(size, Transform::Rotate);
            transformEntities(objects, size, Transform::Rotate);
            std::swap(size.x, size.z);
            if (turn % step)
                continue;
            Box target(turnPos(o.source.lo, o, turn), turnPos(o.source.hi, o, turn));
            if (!legal(target.lo) || !legal(target.hi) || target.hi.y > o.clipY)
                fail("Copy exceeds visible limits.");
            plan.extent.add(target.lo);
            plan.extent.add(target.hi);
            if (o.linked) {
                auto &part = *plan.linked;
                part.orientations[part.copies.size()] = turn;
                part.copies.append(target.lo);
                w.visit(target, [&](Pos q, Id) {
                    if (!w.get(turnPos(q, o, 4 - turn)))
                        fail("An existing block would be inside a linked gap.");
                });
            }
            if (!objects.list.empty() && target.intersects(o.source))
                fail("Move the pivot to prevent overlapping furnishings.");
            for (auto &e : objects.list)
                plan.entities.list.push_back(shiftedEntity(e, target.lo));
            if (!coverage.empty()) {
                auto copy = coverage;
                copy.translate(target.lo);
                w.visit(target, [&](Pos q, Id) {
                    if (copy.clears(q) && !w.get(turnPos(q, o, 4 - turn))) {
                        if (o.source.has(q))
                            fail("Clear cells would overlap the original.");
                        if (!plan.collisions++)
                            plan.firstCollision = q;
                    }
                });
                plan.intent.append(copy);
            }
        }
        if (o.linked) {
            auto parts = w.parts;
            if (plan.source < 0)
                parts.append(*plan.linked);
            else
                parts[plan.source] = *plan.linked;
            validateParts(parts);
        }
    }
    w.visit(o.source, [&](Pos p, Id id) {
        if (++plan.originals * qint64(o.total - 1) > 32000000)
            fail("Choose a smaller selection to copy at most 32 million blocks.");
        auto tile = w.tile(p);
        if (tile && o.axis != 1)
            fail("Vertical copies cannot rotate block entity data. Use the XZ plane.");
        for (int turn = step; turn < 4; turn += step) {
            Pos q = turnPos(p, o, turn);
            if (!legal(q))
                fail("Copies exceed the project coordinate limits.");
            if (p.y > o.clipY || q.y > o.clipY)
                fail("The selection or a copy is above Clip Y. Raise the cut or press Y to show all layers.");
            Id next = rotated(id, turn);
            // Inverse lookup detects overlap with the original and earlier arms,
            // independent of source iteration order. Never overwrite another arm.
            bool shared = false;
            for (int earlier = 0; earlier < turn; earlier += step) {
                Pos prior = earlier ? turnPos(q, o, 4 - earlier) : q;
                if (!o.source.has(prior) || !w.get(prior))
                    continue;
                if (!sameState(next, rotated(w.get(prior), earlier)) ||
                    (prior != p && (tile || w.tile(prior))))
                    fail("Different blocks overlap at " + coords(q, ", ") +
                         ". Move the pivot or reduce the selection.");
                shared = true;
                break;
            }
            plan.extent.add(q);
            Id existing = w.get(q);
            if (shared || (existing && sameState(existing, next) && !tile && !w.tile(q))) {
                ++plan.shared;
                continue;
            }
            if (existing && !plan.collisions++)
                plan.firstCollision = q;
            plan.writes.push_back({q, next});
            if (tile) {
                Tag data = *tile;
                for (int n = 0; n < turn; ++n)
                    data = transformedTile(std::move(data), Transform::Rotate);
                plan.tiles.emplace(q, std::move(data));
            }
        }
    });
    if (!plan.originals)
        fail("Select some blocks to repeat.");
    return plan;
}

void RadialPlan::stamp(World &w, bool overwrite) const {
    // Recheck all destinations before any writes if the preview was made earlier.
    if (!overwrite)
        for (const auto &cell : writes)
            if (w.get(cell.pos))
                fail("A copy would replace existing blocks. Adjust the pivot or enable replacement.");
    if (!overwrite && collisions)
        fail("Review the existing blocks before copying.");
    if (!intent.empty()) {
        QList<Pos> remove;
        w.visit(extent, [&](Pos q, Id) {
            if (intent.clears(q))
                remove.append(q);
        });
        for (auto q : remove)
            w.put(q, 0);
        w.intent.append(intent);
    }
    if (linked) {
        if (source < 0)
            w.parts.append(*linked);
        else
            w.parts[source] = *linked;
        validateParts(w.parts);
    }
    stampEntities(w, entities, {});
    for (const auto &cell : writes) {
        auto tile = tiles.find(cell.pos);
        if (w.get(cell.pos) == cell.id && tile == tiles.end() && w.tile(cell.pos))
            w.put(cell.pos, 0);
        w.put(cell.pos, cell.id, tile == tiles.end() ? nullptr : &tile->second);
    }
    if (!writes.empty())
        w.selection = extent;
}

void showRadial(Editor &e) {
    if (!e.w.selection) {
        e.notify("Select a region first  ·  V");
        return;
    }
    RadialOptions o{*e.w.selection};
    if (e.v->cut)
        o.clipY = e.v->planeOrigin.y;
    QDialog d(&e);
    d.setObjectName("radialDialog");
    d.setWindowTitle("Radial copies");
    d.setMinimumWidth(440);
    auto layout = new QVBoxLayout(&d);
    layout->setContentsMargins(20, 18, 20, 18);
    layout->setSpacing(12);
    auto form = new QFormLayout;
    layout->addLayout(form);
    auto plane = new QComboBox;
    plane->setObjectName("radialPlane");
    plane->addItem("XZ   ·   Top", 1);
    plane->addItem("XY   ·   Front", 2);
    plane->addItem("YZ   ·   Right", 0);
    plane->setCurrentIndex(plane->findData(e.v->planeAxis));
    form->addRow("Plane", plane);
    auto count = new QComboBox;
    count->addItem("4 positions   ·   90° steps", 4);
    count->addItem("2 positions   ·   180° apart", 2);
    form->addRow("Including original", count);
    auto fields = new QHBoxLayout;
    form->addRow("Pivot", fields);
    QDoubleSpinBox *coordsBox[3];
    for (int i = 0; i < 3; ++i) {
        auto box = coordsBox[i] = new QDoubleSpinBox;
        auto name = QString("XYZ").mid(i, 1);
        box->setObjectName("pivot" + name);
        box->setPrefix(name + "   ");
        box->setRange(-30000000, 30000000);
        box->setDecimals(1);
        box->setSingleStep(.5);
        box->setKeyboardTracking(false);
        box->setLocale(QLocale::c());
        fields->addWidget(box);
    }
    auto presets = new QHBoxLayout;
    layout->addLayout(presets);
    auto edge = new QPushButton("Beside selection"), center = new QPushButton("Selection center"),
         origin = new QPushButton("Origin");
    for (auto button : {edge, center, origin}) {
        presets->addWidget(button);
        button->setAutoDefault(false);
    }
    auto summary = new QLabel;
    summary->setObjectName("radialSummary");
    summary->setWordWrap(true);
    summary->setMinimumHeight(54);
    layout->addWidget(summary);
    auto replace = new QCheckBox("Replace occupied blocks");
    layout->addWidget(replace);
    auto linked = new QCheckBox("Link wings to source");
    linked->setObjectName("radialLinks");
    layout->addWidget(linked);
    auto actions = new QDialogButtonBox(QDialogButtonBox::Cancel);
    auto create = actions->addButton("Create copies", QDialogButtonBox::AcceptRole);
    create->setObjectName("export");
    create->setDefault(true);
    layout->addWidget(actions);
    QObject::connect(actions, &QDialogButtonBox::accepted, &d, &QDialog::accept);
    QObject::connect(actions, &QDialogButtonBox::rejected, &d, &QDialog::reject);
    RadialPlan plan;
    auto enable = [&] {
        create->setEnabled(!plan.writes.empty() && (!plan.collisions || replace->isChecked()));
    };
    auto refresh = [&] {
        o.axis = plane->currentData().toInt();
        o.total = count->currentData().toInt();
        linked->setEnabled(o.axis == 1);
        o.linked = linked->isEnabled() && linked->isChecked();
        for (int i = 0; i < 3; ++i) {
            auto box = coordsBox[i];
            QSignalBlocker block(box);
            box->setVisible(i != o.axis);
            o.pivotTwice[i] = qRound(box->value() * 2);
            box->setValue(o.pivotTwice[i] * .5);
        }
        plan = {};
        replace->setChecked(false);
        try {
            plan = radialPlan(e.w, o);
            auto text = QString("%1 selected   ·   %2 new   ·   %3 shared\n%4 overall")
                            .arg(plan.originals)
                            .arg(plan.writes.size() - plan.collisions)
                            .arg(plan.shared)
                            .arg(dims(plan.extent.size()));
            if (plan.collisions)
                text += QString("\n%1 occupied   ·   First at %2")
                            .arg(plan.collisions)
                            .arg(coords(plan.firstCollision, ", "));
            if (!plan.tiles.empty())
                text += "\nAttached data rotates with each copy.";
            if (plan.writes.empty())
                text += "\nAll positions already match.";
            summary->setText(text);
        } catch (const std::exception &ex) {
            summary->setText(ex.what());
        }
        replace->setVisible(plan.collisions > 0);
        enable();
    };
    auto preset = [&](QPushButton *choice) {
        auto twice = choice == origin ? Pos(0) : o.source.lo + o.source.hi;
        if (choice == edge) {
            auto [a, b] = axes(plane->currentData().toInt());
            if (o.source.size()[a] > o.source.size()[b])
                std::swap(a, b);
            twice[b] = 2 * o.source.lo[b] - o.source.size()[a] - 1;
        }
        for (int i = 0; i < 3; ++i) {
            QSignalBlocker block(coordsBox[i]);
            coordsBox[i]->setValue(twice[i] * .5);
        }
        refresh();
    };
    for (auto button : {edge, center, origin})
        QObject::connect(button, &QPushButton::clicked, &d, [&, button] { preset(button); });
    for (auto box : coordsBox)
        QObject::connect(box, &QDoubleSpinBox::valueChanged, &d, refresh);
    QObject::connect(plane, &QComboBox::currentIndexChanged, &d, [&] { preset(edge); });
    QObject::connect(count, &QComboBox::currentIndexChanged, &d, refresh);
    QObject::connect(replace, &QCheckBox::toggled, &d, enable);
    QObject::connect(linked, &QCheckBox::toggled, &d, refresh);
    preset(edge);
    if (d.exec() && create->isEnabled())
        e.apply("Radial copies", [&] { plan.stamp(e.w, replace->isChecked()); });
}
