#include "revisions.h"
#include "detailpanel.h"
#include "details.h"
#include "installed.h"
#include "editor.h"
#include "planning.h"
#include "site.h"
#include <QtEndian>
#include <bit>

namespace {
using ReadForm = std::function<Tag()>;
template <class T> T *named(T *w, QString name) {
    w->setObjectName(name);
    return w;
}
QLabel *note(QString message) {
    auto line = named(new QLabel(message), "muted");
    line->setWordWrap(true);
    line->setTextFormat(Qt::PlainText);
    return line;
}
QComboBox *choices(QString name, QStringList values, QString current = {}) {
    auto box = named(new QComboBox, name);
    box->addItems(values);
    if (!current.isEmpty() && !values.contains(current))
        box->addItem(current);
    if (!current.isEmpty())
        box->setCurrentText(current);
    return box;
}

const QStringList dyes{"white",      "orange", "magenta", "light_blue", "yellow", "lime",  "pink", "gray",
                       "light_gray", "cyan",   "purple",  "blue",       "brown",  "green", "red",  "black"};
const QColor colors[]{"#f9fffe", "#f9801d", "#c74ebd", "#3ab3da", "#fed83d", "#80c71f", "#f38baa", "#474f52",
                      "#9d9d97", "#169c9c", "#8932b8", "#3c44aa", "#835432", "#5e7c16", "#b02e26", "#1d1d21"};
} // namespace
QColor dye(QString name) {
    int index = dyes.indexOf(name);
    return index < 0 ? QColor(Qt::gray) : colors[index];
}
namespace {
QComboBox *colorChoice(QString name, QString current) {
    auto box = choices(name, dyes, current);
    for (int i = 0; i < dyes.size(); ++i) {
        QPixmap chip(16, 16);
        chip.fill(colors[i]);
        box->setItemIcon(i, chip);
    }
    return box;
}
QStringList itemNames(Assets &assets) {
    // Use this installation's actual item definitions, including non-block items.
    QStringList names;
    if (assets.jar) {
        constexpr QByteArrayView prefix = "assets/minecraft/items/";
        for (auto i = zip_get_num_entries(assets.jar, 0); i > 0; i--) {
            auto path = zip_get_name(assets.jar, i - 1, 0);
            if (!path)
                continue;
            QByteArrayView file(path);
            if (file.startsWith(prefix) && file.endsWith(".json"))
                names << QString::fromUtf8(file.sliced(prefix.size()).chopped(5));
        }
    }
    if (names.isEmpty())
        names = blockRegistry().keys() +
                QStringList{"diamond", "emerald", "apple", "bread", "iron_helmet", "iron_sword"};
    names.sort();
    return names;
}
QLineEdit *picker(QString name, const QStringList &names, QString value) {
    if (value.startsWith("minecraft:"))
        value.remove(0, 10);
    auto field = named(new QLineEdit(value), name);
    auto complete = new QCompleter(names, field);
    complete->setFilterMode(Qt::MatchContains);
    field->setCompleter(complete);
    field->setPlaceholderText("Type an item ID");
    field->setClearButtonEnabled(true);
    return field;
}
QString itemId(QLineEdit *field) {
    auto item = field->text().trimmed();
    return item.isEmpty() || item.contains(':') ? item : "minecraft:" + item;
}
Tag stack(const QStringList &names, const Tag &old, QString id, int count = 1) {
    if (id.isEmpty())
        return {};
    if (id == old.text("id") && old.value("count", 1) == count)
        return old;
    if (id != old.text("id") &&
        (!id.startsWith("minecraft:") || id == "minecraft:air" || !names.contains(id.mid(10))))
        fail("Choose an item from the list. Unknown item " + id + ".");
    if (count > stackLimit(id))
        fail(QString("%1 stacks to %2. Reduce the count.").arg(id).arg(stackLimit(id)));
    Tag next = id == old.text("id") ? old : Tag{};
    next["id"] = id;
    next["count"] = count;
    return next;
}

ReadForm signForm(QVBoxLayout *layout, Tag original) {
    struct Side {
        QString key;
        QLineEdit *lines[4];
        QToolButton *bold[4], *italic[4];
        QComboBox *ink[4];
        QComboBox *color;
        QCheckBox *glow;
    };
    QList<Side> sides;
    auto columns = new QHBoxLayout;
    layout->addLayout(columns);
    for (const QString key : {"front_text", "back_text"}) {
        const auto &text = original.at(key);
        const auto &lines = signMessages(original, key);
        auto col = new QVBoxLayout;
        columns->addLayout(col);
        col->addWidget(new QLabel(sides.empty() ? "Front" : "Back"));
        Side side;
        side.key = key;
        for (int i = 0; i < 4; i++) {
            auto field = named(new QLineEdit, side.key + QString::number(i));
            field->setPlaceholderText("Line " + QString::number(i + 1));
            field->setAlignment(Qt::AlignCenter);
            auto row = new QHBoxLayout;
            row->setSpacing(3);
            col->addLayout(row);
            row->addWidget(field, 1);
            const auto prior = lines.type ? lines.list[i] : Tag{};
            field->setText(prior.type == 8 ? prior.str : prior.text("text"));
            auto toggle = [&](QString key, QString letter) {
                auto button = named(new QToolButton, side.key + key + QString::number(i));
                button->setText(letter);
                button->setToolTip(key);
                button->setCheckable(true);
                button->setChecked(prior.value(key));
                button->setStyleSheet("QToolButton:checked {background:#206452;color:white;}");
                row->addWidget(button);
                return button;
            };
            side.bold[i] = toggle("bold", "B");
            side.italic[i] = toggle("italic", "I");
            auto ink = side.ink[i] = choices(side.key + "ink" + QString::number(i),
                                             {"Dye", "black", "dark_blue", "dark_green", "dark_aqua",
                                              "dark_red", "dark_purple", "gold", "gray", "dark_gray", "blue",
                                              "green", "aqua", "red", "light_purple", "yellow", "white"},
                                             prior.text("color"));
            ink->setToolTip("Line color · Dye uses the sign color");
            ink->setFixedWidth(98);
            row->addWidget(ink);
            side.lines[i] = field;
        }
        auto color = text.text("color");
        side.color = colorChoice(side.key + "Color", color.isEmpty() ? "black" : color);
        side.glow = new QCheckBox("Glowing text");
        side.glow->setChecked(text.value("has_glowing_text"));
        col->addWidget(side.color);
        col->addWidget(side.glow);
        sides.append(side);
    }
    auto waxed = new QCheckBox("Waxed");
    waxed->setChecked(original.value("is_waxed"));
    layout->addWidget(waxed);
    layout->addWidget(note(
        "Choose a dye per side or override individual lines. Check widths and glyphs in the target pack."));
    return [=]() mutable {
        for (const auto &side : std::as_const(sides)) {
            auto &text = original[side.key];
            auto prior = text.at("messages");
            bool formatted = prior.element == 10 && prior.type == 9;
            for (int i = 0; i < 4; i++)
                formatted |= side.bold[i]->isChecked() || side.italic[i]->isChecked() ||
                             side.ink[i]->currentIndex() > 0;
            auto &lines = text["messages"] = Tag::array(formatted ? 10 : 8);
            for (int i = 0; i < 4; i++) {
                auto value = side.lines[i]->text();
                if (!formatted) {
                    lines.list.emplace_back(value);
                    continue;
                }
                auto line = prior.type == 9 && prior.element == 10 ? prior.list[i] : Tag{};
                line["text"] = value;
                line["bold"] = Tag::scalar(1, side.bold[i]->isChecked());
                line["italic"] = Tag::scalar(1, side.italic[i]->isChecked());
                if (side.ink[i]->currentIndex() > 0)
                    line["color"] = side.ink[i]->currentText();
                else
                    line.fields.erase("color");
                lines.list.push_back(std::move(line));
            }
            text["color"] = side.color->currentText();
            text["has_glowing_text"] = Tag::scalar(1, side.glow->isChecked());
        }
        original["is_waxed"] = Tag::scalar(1, waxed->isChecked());
        return original;
    };
}

} // namespace
// The banner canvas in the client's 64×64 texture occupies the front 20×40 pixels.
QImage banner(Assets &assets, Id id, const Tag &data) {
    auto baseColor = base(nameOf(id)).mid(10);
    baseColor.remove("_wall_banner").remove("_banner");
    QImage out(40, 80, QImage::Format_ARGB32_Premultiplied);
    out.fill(dye(baseColor));
    QPainter painter(&out);
    int count = 0;
    for (const auto &layer : data.at("patterns").list) {
        if (++count > 6)
            break;
        auto pattern = layer.text("pattern").section(':', -1);
        auto mask =
            QImage::fromData(assets.read("assets/minecraft/textures/entity/banner/" + pattern + ".png"));
        if (mask.isNull()) {
            if (pattern == "cross") {
                painter.setPen(QPen(dye(layer.text("color")), 8));
                painter.drawLine(out.rect().topLeft(), out.rect().bottomRight());
                painter.drawLine(out.rect().topRight(), out.rect().bottomLeft());
            }
            continue;
        }
        mask = mask.convertToFormat(QImage::Format_ARGB32_Premultiplied);
        QPainter ink(&mask);
        ink.setCompositionMode(QPainter::CompositionMode_SourceIn);
        ink.fillRect(mask.rect(), dye(layer.text("color")));
        ink.end();
        auto u = mask.width() / 64., v = mask.height() / 64.;
        painter.drawImage(QRectF(out.rect()), mask, QRectF(u, v, 20 * u, 40 * v));
    }
    return out;
}

namespace {
ReadForm bannerForm(QVBoxLayout *layout, Assets &assets, Id id, Tag original) {
    const auto &layers = original.at("patterns").list;
    if (layers.size() > 6 || original.at("Patterns").type)
        fail("This banner uses legacy or extended layers. Its original data is protected.");
    const QStringList patterns{"None",
                               "border",
                               "bricks",
                               "circle",
                               "creeper",
                               "cross",
                               "curly_border",
                               "diagonal_left",
                               "diagonal_right",
                               "diagonal_up_left",
                               "diagonal_up_right",
                               "flow",
                               "flower",
                               "globe",
                               "gradient",
                               "gradient_up",
                               "guster",
                               "half_horizontal",
                               "half_horizontal_bottom",
                               "half_vertical",
                               "half_vertical_right",
                               "mojang",
                               "piglin",
                               "rhombus",
                               "skull",
                               "small_stripes",
                               "square_bottom_left",
                               "square_bottom_right",
                               "square_top_left",
                               "square_top_right",
                               "straight_cross",
                               "stripe_bottom",
                               "stripe_center",
                               "stripe_downleft",
                               "stripe_downright",
                               "stripe_left",
                               "stripe_middle",
                               "stripe_right",
                               "stripe_top",
                               "triangle_bottom",
                               "triangle_top",
                               "triangles_bottom",
                               "triangles_top"};
    auto grid = new QGridLayout;
    layout->addLayout(grid);
    auto preview = new QLabel;
    preview->setAlignment(Qt::AlignCenter);
    grid->addWidget(preview, 0, 3, 6, 1);
    QList<QPair<QComboBox *, QComboBox *>> rows;
    for (int i = 0; i < 6; i++) {
        const auto layer = i < int(layers.size()) ? layers[i] : Tag{};
        auto pattern = layer.text("pattern");
        if (pattern.startsWith("minecraft:"))
            pattern.remove(0, 10);
        if (i < int(layers.size()) && (!patterns.contains(pattern) || !dyes.contains(layer.text("color"))))
            fail("This banner uses custom patterns. Its original data is protected.");
        auto shape = choices("pattern" + QString::number(i), patterns, pattern);
        auto ink = colorChoice("dye" + QString::number(i), layer.text("color"));
        grid->addWidget(new QLabel(QString::number(i + 1)), i, 0);
        grid->addWidget(shape, i, 1);
        grid->addWidget(ink, i, 2);
        rows.emplaceBack(shape, ink);
    }
    ReadForm read = [=] {
        auto next = original;
        auto &layers = next["patterns"] = Tag::array();
        for (int i = 0; i < rows.size(); i++) {
            auto [shape, ink] = rows[i];
            if (!shape->currentIndex())
                continue;
            const auto &old = original.at("patterns").list;
            Tag layer = i < int(old.size()) ? old[i] : Tag{};
            layer["pattern"] = "minecraft:" + shape->currentText();
            layer["color"] = ink->currentText();
            layers.list.push_back(std::move(layer));
        }
        return next;
    };
    auto render = [=, &assets] {
        preview->setPixmap(QPixmap::fromImage(banner(assets, id, read()).scaled(96, 192)));
    };
    for (auto [shape, ink] : rows)
        for (auto box : {shape, ink})
            QObject::connect(box, &QComboBox::currentIndexChanged, preview, render);
    render();
    layout->addWidget(note(assets.jar ? "Later layers cover earlier layers. Choose None to remove a layer."
                                      : "Install a local Minecraft client to preview the pattern masks. Only "
                                        "the base color is shown."));
    return read;
}

ReadForm storageForm(QVBoxLayout *layout, const QStringList &items, Tag original, int size) {
    QMap<int, Tag> before;
    const auto positions = storageSlots(original, size);
    for (auto [slot, index] : positions.asKeyValueRange())
        before[slot] = original.at("Items").list.at(index);
    auto table = new QTableWidget(size, 2);
    table->setHorizontalHeaderLabels({"Item ID", "Count"});
    table->horizontalHeader()->setSectionResizeMode(0, QHeaderView::Stretch);
    table->verticalHeader()->setDefaultSectionSize(38);
    layout->addWidget(table, 1);
    for (int i = 0; i < size; i++) {
        auto name = picker("item" + QString::number(i), items, before.value(i).text("id"));
        auto count = named(new QSpinBox, "count" + QString::number(i));
        count->setRange(1, 99);
        count->setValue(before.value(i).value("count", 1));
        table->setCellWidget(i, 0, name);
        table->setCellWidget(i, 1, count);
    }
    layout->addWidget(
        note("Clear the item ID to empty a slot. Replacing an item also replaces its custom components."));
    return [=] {
        Tag result = original;
        auto &stacks = result["Items"] = Tag::array();
        for (int i = 0; i < size; i++) {
            auto id = itemId(static_cast<QLineEdit *>(table->cellWidget(i, 0)));
            if (id.isEmpty())
                continue;
            auto next =
                stack(items, before.value(i), id, static_cast<QSpinBox *>(table->cellWidget(i, 1))->value());
            if (!before.contains(i) || !next.at("Slot").type)
                next["Slot"] = i;
            stacks.list.push_back(std::move(next));
        }
        return result;
    };
}

Tag vectorTag(std::initializer_list<float> values) {
    auto v = Tag::array(5);
    for (auto x : values)
        v.list.push_back(Tag::real(x));
    return v;
}
const QStringList objects{"armor_stand", "block_display",   "item_display", "text_display",
                          "item_frame",  "glow_item_frame", "painting"};

const QStringList paintings{"alban", "aztec", "aztec2", "bomb", "kebab", "meditative", "plant", "wasteland"};
constexpr Pos wallNormals[]{{0, 0, 1}, {-1, 0, 0}, {0, 0, -1}, {1, 0, 0}};
constexpr int frameFacing[]{3, 4, 2, 5};

ReadForm objectForm(QVBoxLayout *layout, Editor &editor, QString type, const QStringList &items, Tag old,
                    Pos at) {
    bool create = old.text("id").isEmpty();
    if (old.at("Passengers").type || old.at("Leash").type || old.at("leash").type)
        fail("This entity is linked to other objects. Edit the whole group with selection tools.");
    auto vec = old.at("pos").type ? "pos" : "Pos";
    const auto &pos = old.at(vec);
    const auto &rot = old.at("Rotation");
    if ((!create && (pos.element != 6 || pos.list.size() != 3)) ||
        (rot.type && (rot.element != 5 || rot.list.size() != 2)))
        fail("This object has an unsupported position or rotation format.");
    auto form = new QFormLayout;
    layout->addLayout(form);
    bool hanging = type.endsWith("item_frame") || type == "painting";
    bool painting = type == "painting";
    auto attached = entityCell(old);
    if (hanging && !create &&
        (!attached || entityFootprint(old).volume() != 1 ||
         (painting && !paintings.contains(old.text("variant").section(':', -1)))))
        fail("Use a selection to move this imported hanging. Its variant and data are protected.");
    auto xyz = new QHBoxLayout;
    form->addRow("Position", xyz);
    QList<QDoubleSpinBox *> fields;
    for (int i = 0; i < 3; i++) {
        auto box = named(new QDoubleSpinBox, "object" + QString("XYZ").mid(i, 1));
        box->setPrefix(QString("XYZ").mid(i, 1) + "  ");
        box->setDecimals(4);
        box->setRange(-30000000, 30000000);
        box->setSingleStep(.25);
        box->setValue(create ? at[i] + (i == 1 ? 0. : .5) : pos.list[i].asDouble());
        if (hanging) {
            box->setDecimals(0);
            box->setSingleStep(1);
            box->setValue(create ? at[i] : (*attached)[i]);
        }
        xyz->addWidget(box);
        fields.append(box);
    }
    auto yaw = named(new QDoubleSpinBox, "objectYaw");
    yaw->setSuffix("°");
    yaw->setDecimals(2);
    yaw->setRange(-360., 360.);
    yaw->setSingleStep(45.);
    if (rot.type)
        yaw->setValue(std::remainder(std::bit_cast<float>(quint32(rot.list.front().num)), 360.f));
    if (!hanging)
        form->addRow("Yaw", yaw);
    else {
        yaw->setParent(layout->parentWidget());
        yaw->hide();
    }
    auto startYaw = yaw->value();
    std::function<void(Tag &)> change;
    if (hanging) {
        auto face = choices("wallFacing", {"South (+Z)", "West (−X)", "North (−Z)", "East (+X)"});
        Pos dir = create ? editor.v->hit.n : entityNormal(old);
        auto current = std::find(std::begin(wallNormals), std::end(wallNormals), dir);
        if (current != std::end(wallNormals))
            face->setCurrentIndex(int(current - std::begin(wallNormals)));
        else if (!create)
            fail("Use selection tools to move a floor or ceiling frame.");
        form->addRow("Faces", face);
        QComboBox *variant = nullptr;
        QLineEdit *item = nullptr;
        QSpinBox *turn = nullptr;
        if (painting) {
            variant = choices("artVariant", paintings, old.text("variant").section(':', -1));
            form->addRow("Painting · 1 × 1", variant);
        } else {
            item = picker("frameItem", items, old.at("Item").text("id"));
            form->addRow("Item", item);
            turn = named(new QSpinBox, "frameTurn");
            turn->setRange(0, 7);
            turn->setValue(old.value("ItemRotation"));
            form->addRow("45° steps", turn);
        }
        layout->addWidget(note("Position is the empty cell in front of the backing wall."));
        change = [=](Tag &next) {
            int f = face->currentIndex();
            auto n = wallNormals[f];
            Pos p;
            auto &a = next["block_pos"] = Tag::scalar(11);
            a.bytes.resize(12);
            for (int i = 0; i < 3; i++) {
                p[i] = int(fields[i]->value());
                next[vec].list[i] = Tag::dbl(p[i] + .5 - .46875 * n[i]);
            }
            qToBigEndian<qint32>(&p[0], 3, a.bytes.data());
            for (auto key : {"TileX", "TileY", "TileZ", "facing", "Facing"})
                next.fields.erase(key);
            next["Rotation"] = vectorTag({float(f * 90), 0});
            if (painting) {
                next["facing"] = Tag::scalar(1, f);
                next["variant"] = "minecraft:" + variant->currentText();
            } else {
                next["Facing"] = Tag::scalar(1, frameFacing[f]);
                auto desired = itemId(item);
                if (desired.isEmpty())
                    next.fields.erase("Item");
                else if (desired != old.at("Item").text("id"))
                    next["Item"] = stack(items, {}, desired);
                next["ItemRotation"] = Tag::scalar(1, turn->value());
            }
        };
    } else if (type == "armor_stand") {
        if (old.at("ArmorItems").type || old.at("HandItems").type)
            fail("This stand uses legacy equipment slots. Its contents are protected.");
        auto equip = old.at("equipment");
        auto head = picker("headItem", items, equip.at("head").text("id"));
        auto hand = picker("handItem", items, equip.at("mainhand").text("id"));
        form->addRow("Head", head);
        form->addRow("Main hand", hand);
        auto arms = new QCheckBox("Show arms");
        auto small = new QCheckBox("Small");
        auto plate = new QCheckBox("Show base plate");
        arms->setChecked(create || old.value("ShowArms"));
        small->setChecked(old.value("Small"));
        plate->setChecked(!old.value("NoBasePlate"));
        auto toggles = new QHBoxLayout;
        for (auto check : {arms, small, plate})
            toggles->addWidget(check);
        form->addRow("", toggles);
        auto poses = named(new QTableWidget(6, 3), "pose");
        poses->setHorizontalHeaderLabels({"X°", "Y°", "Z°"});
        const QStringList limbs{"Head", "Body", "LeftArm", "RightArm", "LeftLeg", "RightLeg"};
        poses->setVerticalHeaderLabels(limbs);
        poses->horizontalHeader()->setSectionResizeMode(QHeaderView::Stretch);
        poses->setMinimumHeight(140);
        poses->verticalHeader()->setDefaultSectionSize(34);
        for (int limb = 0; limb < 6; limb++) {
            auto &angles = old.at("Pose").at(limbs[limb]);
            if (angles.type && (angles.element != 5 || angles.list.size() != 3))
                fail("This imported pose has an unknown format.");
            for (int i = 0; i < 3; i++) {
                auto v = named(new QDoubleSpinBox, limbs[limb] + QString::number(i));
                v->setRange(-360, 360);
                v->setSingleStep(5);
                if (angles.type)
                    v->setValue(std::bit_cast<float>(quint32(angles.list[i].num)));
                v->setProperty("initialAngle", v->value());
                poses->setCellWidget(limb, i, v);
            }
        }
        layout->addWidget(poses, 1);
        change = [=](Tag &next) {
            for (int limb = 0; limb < 6; limb++) {
                Tag angles = Tag::array(5);
                bool edited = false;
                for (int i = 0; i < 3; i++) {
                    auto v = static_cast<QDoubleSpinBox *>(poses->cellWidget(limb, i));
                    edited |= v->value() != v->property("initialAngle").toDouble();
                    angles.list.push_back(Tag::real(v->value()));
                }
                if (edited)
                    next["Pose"][limbs[limb]] = std::move(angles);
            }
            next["Small"] = Tag::scalar(1, small->isChecked());
            next["ShowArms"] = Tag::scalar(1, arms->isChecked());
            next["NoBasePlate"] = Tag::scalar(1, !plate->isChecked());
            auto slot = [&](QString key, QLineEdit *field) {
                auto selected = itemId(field);
                if (selected == equip.at(key).text("id"))
                    return;
                if (selected.isEmpty())
                    next["equipment"].fields.erase(key);
                else
                    next["equipment"][key] = stack(items, {}, selected);
            };
            slot("head", head);
            slot("mainhand", hand);
        };
    } else {
        auto scale = named(new QDoubleSpinBox, "displayScale");
        scale->setRange(.05, 16.);
        scale->setSingleStep(.125);
        scale->setDecimals(3);
        scale->setValue(1.);
        auto &existingScale = old.at("transformation").at("scale");
        bool uniform = existingScale.element == 5 && existingScale.list.size() == 3 &&
                       existingScale.list[0] == existingScale.list[1] &&
                       existingScale.list[0] == existingScale.list[2];
        if (uniform)
            scale->setValue(std::bit_cast<float>(quint32(existingScale.list[0].num)));
        double initialScale = scale->value();
        if (create || uniform)
            form->addRow("Scale", scale);
        else {
            delete scale;
            scale = nullptr;
        }
        if (type == "block_display") {
            const auto &stateTag = old.at("block_state");
            Props props;
            for (const auto &[key, val] : stateTag.at("Properties").fields)
                props[key] = val.str;
            auto current = create ? nameOf(editor.v->selected) : state(stateTag.text("Name"), props);
            auto field = picker("displayBlock", blockRegistry().keys(), current);
            field->setPlaceholderText("Block ID and optional [properties]");
            form->insertRow(2, "Block", field);
            change = [=](Tag &next) {
                auto name = itemId(field);
                if (!create && name == current)
                    return;
                if (name.isEmpty() || !name.startsWith("minecraft:") ||
                    !blockRegistry().contains(base(name).mid(10)))
                    fail("Choose a vanilla block.");
                auto id = block(name);
                auto problem = stateProblem(id);
                if (!id || !problem.isEmpty())
                    fail(problem.isEmpty() ? "Choose a visible block." : problem);
                Tag data;
                data["Name"] = base(name);
                for (const auto &[key, value] : stateDefaults(id).asKeyValueRange())
                    data["Properties"][key] = value;
                next["block_state"] = data;
            };
        } else if (type == "item_display") {
            auto field = picker("displayItem", items, old.at("item").text("id"));
            form->insertRow(2, "Item", field);
            change = [=](Tag &next) {
                auto name = itemId(field);
                if (name.isEmpty())
                    fail("Choose an item.");
                if (name != old.at("item").text("id"))
                    next["item"] = stack(items, {}, name);
                if (create)
                    next["item_display"] = QString("fixed");
            };
        } else {
            if (old.at("text").type && old.at("text").type != 8)
                fail("Formatted display text is protected.");
            auto text = named(new QPlainTextEdit(old.text("text")), "displayText");
            text->setMaximumHeight(100);
            form->insertRow(2, "Text", text);
            change = [=](Tag &next) {
                if (text->toPlainText().trimmed().isEmpty())
                    fail("Enter display text.");
                next["text"] = text->toPlainText();
            };
        }
        if (scale)
            change = [=](Tag &next) {
                change(next);
                if (!create && scale->value() == initialScale)
                    return;
                float s = scale->value();
                auto offset = [&](float size) {
                    if (type == "block_display")
                        return vectorTag({-.5f * size, 0, -.5f * size});
                    return vectorTag({0, type == "item_display" ? .5f * size : 0, 0});
                };
                auto &t = next["transformation"];
                t["scale"] = vectorTag({s, s, s});
                if (!create && t.at("translation") != offset(initialScale))
                    return; // Imported custom offset.
                t["translation"] = offset(s);
                if (!create)
                    return;
                t["left_rotation"] = t["right_rotation"] = vectorTag({0, 0, 0, 1});
            };
        else
            layout->addWidget(note("Existing display scale and local transforms are preserved."));
    }
    layout->addWidget(note("Position is measured in blocks. Yaw 0 faces south, 90 faces west. Verify poses, "
                           "collisions and resource-pack models in Minecraft."));
    return [=] {
        Tag next = old;
        if (create) {
            next["id"] = "minecraft:" + type;
            next["UUID"] = Tag::scalar(11);
            next["UUID"].bytes = QUuid::createUuid().toRfc4122();
            next[vec] = Tag::array(6);
            next[vec].list.resize(3);
        }
        for (int i = 0; i < 3; i++)
            if (create || std::abs(next[vec].list[i].asDouble() - fields[i]->value()) > .00005)
                next[vec].list[i] = Tag::dbl(fields[i]->value());
        if (!next.at("Rotation").type)
            next["Rotation"] = vectorTag({0, 0});
        if (create || yaw->value() != startYaw)
            next["Rotation"].list[0] = Tag::real(yaw->value());
        change(next);
        return next;
    };
}

} // namespace

// Java 26.3 static BlockState light emission. This pass only estimates light
// propagation. The target runtime resolves shape occlusion and changing states.
int emission(Id id) {
    auto n = base(nameOf(id)).mid(10);
    auto p = stateDefaults(id);
    if (p.value("lit") == "false")
        return 0;
    if (n == "light")
        return p.value("level").toInt();
    if (n.endsWith("candle") || n.endsWith("candle_cake"))
        return 3 * p.value("candles", "1").toInt();
    if (n == "respawn_anchor")
        return p.value("charges").toInt() * 15 / 4;
    if (n == "sea_pickle")
        return p.value("waterlogged") == "true" ? 3 * (1 + p.value("pickles").toInt()) : 0;
    if (n.startsWith("cave_vines"))
        return p.value("berries") == "true" ? 14 : 0;
    if (n.endsWith("copper_bulb")) {
        if (n.contains("exposed"))
            return 12;
        if (n.contains("weathered"))
            return 8;
        if (n.contains("oxidized"))
            return 4;
        return 15;
    }
    if (n.endsWith("copper_lantern") || n.endsWith("froglight"))
        return 15;
    if (n == "glow_lichen")
        return p.values().contains("true") ? 7 : 0;
    if (n == "vault")
        return p.value("vault_state") == "inactive" ? 6 : 12;
    if (n == "trial_spawner") {
        auto s = p.value("trial_spawner_state");
        return s == "inactive" || s == "cooldown" ? 0 : s == "active" ? 8 : 4;
    }
    static const QHash<QString, int> levels{{"torch", 14},
                                            {"wall_torch", 14},
                                            {"copper_torch", 14},
                                            {"copper_wall_torch", 14},
                                            {"end_rod", 14},
                                            {"lantern", 15},
                                            {"sea_lantern", 15},
                                            {"shroomlight", 15},
                                            {"lava", 15},
                                            {"fire", 15},
                                            {"glowstone", 15},
                                            {"jack_o_lantern", 15},
                                            {"lava_cauldron", 15},
                                            {"end_portal", 15},
                                            {"beacon", 15},
                                            {"end_gateway", 15},
                                            {"conduit", 15},
                                            {"campfire", 15},
                                            {"redstone_lamp", 15},
                                            {"soul_torch", 10},
                                            {"soul_wall_torch", 10},
                                            {"soul_lantern", 10},
                                            {"soul_campfire", 10},
                                            {"soul_fire", 10},
                                            {"crying_obsidian", 10},
                                            {"nether_portal", 11},
                                            {"furnace", 13},
                                            {"blast_furnace", 13},
                                            {"smoker", 13},
                                            {"redstone_torch", 7},
                                            {"redstone_wall_torch", 7},
                                            {"redstone_ore", 9},
                                            {"deepslate_redstone_ore", 9},
                                            {"brown_mushroom", 1},
                                            {"brewing_stand", 1},
                                            {"end_portal_frame", 1},
                                            {"dragon_egg", 1},
                                            {"small_amethyst_bud", 1},
                                            {"sculk_sensor", 1},
                                            {"calibrated_sculk_sensor", 1},
                                            {"medium_amethyst_bud", 2},
                                            {"firefly_bush", 2},
                                            {"magma_block", 3},
                                            {"large_amethyst_bud", 4},
                                            {"amethyst_cluster", 5},
                                            {"sculk_catalyst", 6},
                                            {"enchanting_table", 7},
                                            {"ender_chest", 7}};
    return levels.value(n);
}

LightReport lightCheck(Assets &assets, const World &world, Box area, int target) {
    if (!area.valid())
        fail("Place some floor blocks or select a region first.");
    // Include a full light radius beyond the selected floor in all directions.
    Box region(area.lo - 15, area.hi + 15);
    if (region.volume() > 4000000)
        fail("Select a smaller floor or room to analyze the lighting.");
    auto site = siteContext(world);
    auto size = region.size();
    auto index = [&](Pos p) {
        auto q = p - region.lo;
        return (q.y * size.z + q.z) * size.x + q.x;
    };
    struct Cell {
        int light = 0;
        bool opaque = false, empty = true;
    };
    std::vector<Cell> grid(size_t(region.volume()));
    std::deque<Pos> queue;
    QHash<Id, Cell> cache;
    auto collect = [&](Pos p, Id id) {
        if (!cache.contains(id))
            cache[id] = {std::clamp(emission(id), 0, 15),
                         assets.get(id).solid || base(nameOf(id)) == "minecraft:tinted_glass", false};
        auto &cell = grid[index(p)];
        cell = cache[id];
        if (cell.light)
            queue.push_back(p);
    };
    world.visit(region, collect);
    if (site)
        site->terrain.visit(region, [&](Pos p, Id id) {
            if (!world.get(p) && !world.intent.clears(p))
                collect(p, id);
        });
    while (!queue.empty()) {
        auto p = queue.front();
        queue.pop_front();
        int remaining = grid[index(p)].light - 1;
        if (remaining <= 0)
            continue;
        for (auto d : dirs) {
            auto q = p + d;
            if (!region.has(q))
                continue;
            auto &cell = grid[index(q)];
            if (cell.opaque || cell.light >= remaining)
                continue;
            cell.light = remaining;
            queue.push_back(q);
        }
    }
    LightReport report;
    area.each([&](Pos p) {
        auto above = p + Pos(0, 1, 0);
        auto &cell = grid[index(above)];
        if (!grid[index(p)].opaque || !cell.empty || !grid[index(above + Pos(0, 1, 0))].empty)
            return;
        report.checked++;
        report.minimum = std::min(report.minimum, cell.light);
        if (cell.light >= target)
            return;
        report.below++;
        if (report.spots.size() < 200 || cell.light < report.spots.rbegin()->first) {
            report.spots.emplace(cell.light, above);
            if (report.spots.size() > 200)
                report.spots.erase(std::prev(report.spots.end()));
        }
    });
    return report;
}

namespace {
void lightingTab(QDialog &dialog, QVBoxLayout *layout, Editor &editor, Box area) {
    auto row = new QHBoxLayout;
    layout->addLayout(row);
    row->addWidget(new QLabel("Minimum block light"));
    auto level = named(new QSpinBox, "lightGoal");
    level->setAccessibleName("Minimum block light");
    level->setRange(1, 15);
    level->setValue(8);
    row->addWidget(level);
    auto scope = named(new QComboBox, "lightScope");
    scope->setAccessibleName("Lighting analysis area");
    if (!editor.w.selection && !editor.w.entities.list.empty()) {
        Box floors;
        for (const auto &obj : editor.w.entities.list)
            if (auto cell = entityCell(obj))
                floors.add(*cell + dirs[3]);
        if (floors.valid())
            scope->addItem(QString("Below furniture · Y %1 to %2").arg(floors.lo.y).arg(floors.hi.y),
                           QVariantList{floors.lo.y, floors.hi.y});
    }
    scope->addItem(editor.w.selection ? "Selection" : "Full visible site");
    row->addWidget(scope);
    row->addStretch();
    auto run = named(new QPushButton("Analyze"), "analyzeLight");
    row->addWidget(run);
    auto summary = named(note("Checks air above solid floors with two blocks of headroom."), "lightSummary");
    layout->addWidget(summary);
    auto list = named(new QListWidget, "lightSpots");
    list->setAccessibleName("Low-light locations");
    layout->addWidget(list, 1);
    auto empty = new QLabel;
    empty->setAlignment(Qt::AlignCenter);
    empty->setWordWrap(true);
    empty->setObjectName("muted");
    layout->addWidget(empty, 1);
    auto invalidate = [=] {
        list->clear();
        list->hide();
        summary->setText("Checks air above solid floors with two blocks of headroom.");
        empty->setText("Choose Analyze to find spots below the minimum light level.");
        empty->show();
    };
    QObject::connect(level, &QSpinBox::valueChanged, list, invalidate);
    QObject::connect(scope, &QComboBox::currentIndexChanged, list, invalidate);
    invalidate();
    layout->addWidget(
        note("Double-click a result or press Enter to locate it. Shows up to 200 darkest spots. Static "
             "estimate including "
             "the site. Check skylight, partial blocks, animated sources and pack effects in Minecraft."));
    QObject::connect(run, &QPushButton::clicked, &dialog, [=, &editor] {
        list->clear();
        try {
            auto region = area;
            auto bounds = scope->currentData().toList();
            if (bounds.size() == 2) {
                region.lo.y = bounds[0].toInt();
                region.hi.y = bounds[1].toInt();
            }
            auto result = lightCheck(editor.assets, editor.w, region, level->value());
            summary->setText(result.checked
                                 ? QString("%1 of %2 floor cells below %3   ·   Lowest estimated light %4")
                                       .arg(result.below)
                                       .arg(result.checked)
                                       .arg(level->value())
                                       .arg(result.minimum)
                                 : "No solid floors with two empty blocks above them in this area.");
            for (auto [light, p] : result.spots) {
                auto item =
                    new QListWidgetItem(QString("Light %1     ·     %2").arg(light).arg(coords(p)), list);
                item->setData(Qt::UserRole, QVariantList{p.x, p.y, p.z});
            }
            list->setVisible(list->count() > 0);
            empty->setVisible(list->count() == 0);
            empty->setText(result.checked ? "All checked cells meet the minimum." : "Try a larger area.");
        } catch (const std::exception &ex) {
            summary->setText(ex.what());
            empty->hide();
        }
    });
    QObject::connect(list, &QListWidget::itemActivated, &dialog, [&](QListWidgetItem *item) {
        auto xyz = item->data(Qt::UserRole).toList();
        Pos p{xyz[0].toInt(), xyz[1].toInt(), xyz[2].toInt()};
        editor.setSelection(Box(p, p));
        editor.v->target = V3(p) + .5f;
        editor.v->distance = 18;
        if (editor.v->cut && p.y > editor.v->planeOrigin.y)
            editor.v->layer(p.y, true);
        editor.v->update();
        dialog.reject();
    });
}
} // namespace

void showDetailPanel(Editor &editor, int object, std::optional<Pos> target) {
    auto &w = editor.w;
    auto view = editor.v;
    auto area = target ? view->visibleBounds() : w.selection.value_or(view->visibleBounds());
    auto at = target                ? *target
              : w.selection         ? area.lo
              : editor.v->hit.valid ? editor.v->hit.p
                                    : Pos(glm::floor(editor.v->target));
    auto picked = at;
    if (view->visibleBlock(at))
        at += target && view->hit.found ? view->hit.n : dirs[2];
    QDialog d(&editor);
    d.setObjectName("detailPanel");
    d.setWindowTitle("Details and lighting");
    d.resize(770, 570);
    auto layout = new QVBoxLayout(&d);
    auto tabs = named(new QTabWidget, "detailTabs");
    layout->addWidget(tabs, 1);
    auto addPage = [&](QString title) {
        auto page = new QWidget;
        auto inner = new QVBoxLayout(page);
        tabs->addTab(page, title);
        return inner;
    };
    auto blocks = addPage("Block details");
    auto furniture = addPage("Furniture");
    auto lighting = addPage("Lighting");
    lightingTab(d, lighting, editor, area);

    auto itemList = itemNames(editor.assets);
    auto blockBox = choices("detailBlock", {});
    QList<Pos> points;
    QHash<Id, QString> kinds;
    auto collect = [&](Pos p, Id id) {
        if (!kinds.contains(id))
            kinds[id] = editableTileType(id);
        if (!kinds[id].isEmpty() && points.size() < 10001)
            points.append(p);
    };
    w.visit(area, collect);
    if (view->survey && view->showTerrain)
        view->survey->terrain.visit(area, [&](Pos p, Id id) {
            if (!w.get(p) && !w.intent.clears(p))
                collect(p, id);
        });
    if (points.size() > 10000) {
        blocks->addWidget(note("Select a smaller area to edit individual details."));
        points.clear();
    }
    std::ranges::sort(points, [](Pos a, Pos b) { return std::tie(a.y, a.z, a.x) < std::tie(b.y, b.z, b.x); });
    for (auto p : points)
        blockBox->addItem(pretty(view->visibleBlock(p)) + "    ·    " + coords(p));
    if (int index = points.indexOf(picked); index >= 0)
        blockBox->setCurrentIndex(index);
    blocks->addWidget(blockBox);
    blockBox->setVisible(!points.isEmpty());
    blockBox->setAccessibleName("Block to edit");
    auto objectBox = choices("detailObject", {});
    for (int i = 0; i < int(w.entities.list.size()); i++) {
        const auto &obj = w.entities.list[i];
        auto kind = obj.text("id");
        if (kind.startsWith("minecraft:"))
            kind = kind.mid(10);
        if (!objects.contains(kind) || (w.selection && !entityInside(obj, area)))
            continue;
        if (auto p = entityCell(obj))
            objectBox->addItem(kind.replace('_', ' ') + "    ·    " + coords(*p), i);
    }
    for (int i = 0; i < objects.size(); i++)
        objectBox->addItem("Add " + QString(objects[i]).replace('_', ' '), -1 - i);
    if (target)
        objectBox->setCurrentIndex(objectBox->findData(object));
    furniture->addWidget(objectBox);
    objectBox->setAccessibleName("Furniture to edit or add");
    auto changes = named(new QPlainTextEdit, "detailChanges");
    changes->setReadOnly(true);
    changes->setFixedHeight(58);
    changes->setAccessibleName("Pending changes");
    layout->addWidget(changes);
    auto message = note("");
    layout->addWidget(message);
    auto actions = new QHBoxLayout;
    layout->addLayout(actions);
    auto remove = new QPushButton("Delete object…");
    remove->setAutoDefault(false);
    actions->addWidget(remove);
    actions->addStretch();
    auto cancel = new QPushButton("Cancel");
    auto apply = named(new QPushButton("Apply"), "export");
    auto advance = named(new QPushButton("Apply and next"), "detailAdvance");
    actions->addWidget(advance);
    actions->addWidget(cancel);
    actions->addWidget(apply);
    QObject::connect(cancel, &QPushButton::clicked, &d, &QDialog::reject);

    QWidget *forms[2]{};
    ReadForm read[2];
    std::optional<Tag> initial[2];
    auto preview = [&] {
        view->showFootprint(nullptr);
        changes->hide();
        int page = tabs->currentIndex();
        apply->setEnabled(false);
        advance->setEnabled(false);
        if (page == 2 || !read[page])
            return;
        message->clear();
        try {
            auto trial = read[page]();
            if (initial[page]) {
                auto diff = changedDetails(*initial[page], trial);
                if (!diff.isEmpty()) {
                    changes->setPlainText(diff);
                    changes->show();
                }
            }
            if (page) {
                if (!entityCell(trial))
                    fail("The object is outside the project.");
                view->showFootprint(&trial);
                if (!view->detailIssue.isEmpty())
                    fail(view->detailIssue);
                int i = objectBox->currentData().toInt();
                if (view->cut && (entityCell(trial)->y > view->planeOrigin.y ||
                                  (i >= 0 && entityCell(w.entities.list.at(i))->y > view->planeOrigin.y)))
                    fail("Turn off Clip Y to edit an object above the visible layers.");
                message->setText("Green marks the footprint. Blue marks the supporting block.");
            }
            message->setStyleSheet({});
            apply->setEnabled(true);
            advance->setEnabled(page == 0);
        } catch (const std::exception &ex) {
            message->setStyleSheet("color:#ffb5a4;");
            message->setText(ex.what());
        }
    };
    auto update = [&] {
        int page = tabs->currentIndex();
        message->clear();
        remove->setVisible(page == 1 && objectBox->currentData().toInt() >= 0);
        advance->setVisible(page == 0 && points.size() > 1);
        apply->setVisible(page < 2);
        cancel->setText(page == 2 ? "Close" : "Cancel");
        preview();
    };
    auto load = [&](int page) {
        delete forms[page];
        auto frame = forms[page] = new QWidget;
        (page ? furniture : blocks)->addWidget(frame, 1);
        auto inside = new QVBoxLayout(frame);
        inside->setContentsMargins(0, 0, 0, 0);
        read[page] = {};
        try {
            if (page) {
                int i = objectBox->currentData().toInt();
                auto old = i < 0 ? Tag{} : w.entities.list.at(i);
                auto type = i < 0 ? objects.at(-1 - i) : old.text("id").section(':', -1);
                read[page] = objectForm(inside, editor, type, itemList, old, at);
                initial[page] = i >= 0 ? std::optional<Tag>(old) : std::nullopt;
            } else {
                if (points.isEmpty())
                    fail("Place or select a sign, banner, chest, barrel, shulker box, hopper, dropper or "
                         "dispenser to edit it here.");
                auto p = points.at(blockBox->currentIndex());
                auto id = view->visibleBlock(p);
                auto kind = kinds.value(id);
                auto tile = w.get(p) ? w.tile(p) : view->survey->terrain.tile(p);
                Tag data = tile ? *tile : Tag{};
                if (!data.text("id").isEmpty() && data.text("id") != "minecraft:" + kind &&
                    data.text("id") != kind)
                    fail("This block has an unsupported data type. Its data is protected.");
                data["id"] = "minecraft:" + kind;
                if (kind.endsWith("sign"))
                    read[page] = signForm(inside, data);
                else if (kind == "banner")
                    read[page] = bannerForm(inside, editor.assets, id, data);
                else
                    read[page] = storageForm(inside, itemList, data, storageCapacity(kind));
                initial[page] = read[page]();
            }
            for (auto spin : frame->findChildren<QDoubleSpinBox *>())
                QObject::connect(spin, &QDoubleSpinBox::valueChanged, frame, preview);
            for (auto spin : frame->findChildren<QSpinBox *>())
                QObject::connect(spin, &QSpinBox::valueChanged, frame, preview);
            for (auto choice : frame->findChildren<QComboBox *>())
                QObject::connect(choice, &QComboBox::currentIndexChanged, frame, preview);
            for (auto check : frame->findChildren<QAbstractButton *>())
                QObject::connect(check, &QAbstractButton::toggled, frame, preview);
            for (auto field : frame->findChildren<QLineEdit *>())
                if (!qobject_cast<QAbstractSpinBox *>(field->parent()))
                    QObject::connect(field, &QLineEdit::textChanged, frame, preview);
            for (auto field : frame->findChildren<QPlainTextEdit *>())
                QObject::connect(field, &QPlainTextEdit::textChanged, frame, preview);
        } catch (const std::exception &ex) {
            inside->addWidget(note(ex.what()));
        }
        update();
    };
    auto edit = [&](bool deleting, bool keep = false) {
        const int page = tabs->currentIndex();
        int i = objectBox->currentData().toInt();
        if (page == 2 || (!deleting && !read[page]))
            return;
        try {
            auto next = deleting ? Tag{} : read[page]();
            if (page && !deleting && !entityCell(next))
                fail("The object is outside the project.");
            if (page && !deleting) {
                view->showFootprint(&next);
                if (!view->detailIssue.isEmpty())
                    fail(view->detailIssue);
            }
            if (page && editor.v->cut &&
                ((!deleting && entityCell(next)->y > editor.v->planeOrigin.y) ||
                 (i >= 0 && entityCell(w.entities.list.at(i))->y > editor.v->planeOrigin.y)))
                fail("Turn off Clip Y to edit an object above the visible layers.");
            auto rev = w.revision;
            editor.apply(page ? "Furniture" : "Block details", [&] {
                w.active->allowDetailChange = true;
                if (!page) {
                    auto p = points.at(blockBox->currentIndex());
                    w.put(p, view->visibleBlock(p), &next);
                } else if (deleting)
                    w.entities.list.erase(w.entities.list.begin() + i);
                else if (i >= 0)
                    w.entities.list.at(i) = next;
                else
                    w.entities.list.push_back(next);
            });
            if (w.revision != rev && keep)
                blockBox->setCurrentIndex((blockBox->currentIndex() + 1) % blockBox->count());
            else if (w.revision != rev)
                d.accept();
        } catch (const std::exception &ex) {
            message->setText(ex.what());
        }
    };
    QObject::connect(blockBox, &QComboBox::currentIndexChanged, &d, [&] { load(0); });
    QObject::connect(objectBox, &QComboBox::currentIndexChanged, &d, [&] { load(1); });
    QObject::connect(tabs, &QTabWidget::currentChanged, &d, update);
    QObject::connect(apply, &QPushButton::clicked, &d, [&] { edit(false); });
    QObject::connect(advance, &QPushButton::clicked, &d, [&] { edit(false, true); });
    QObject::connect(remove, &QPushButton::clicked, &d, [&] {
        if (QMessageBox::question(&d, "Delete object", "Remove this object and all of its contents?",
                                  QMessageBox::Yes | QMessageBox::Cancel,
                                  QMessageBox::Cancel) == QMessageBox::Yes)
            edit(true);
    });
    if (points.empty() || (target && (object >= 0 || !points.contains(picked))))
        tabs->setCurrentIndex(1);
    load(0);
    load(1);
    if (target && editor.isVisible()) {
        const auto bounds = editor.screen()->availableGeometry();
        int side = view->cursorPos.x() < view->width() / 2 ? bounds.right() - d.width() : bounds.left();
        d.move(side, bounds.center().y() - d.height() / 2);
    }
    d.exec();
    view->showFootprint(nullptr);
}

void drawDetails(QPainter &p, const View &view) {
    p.save();
    p.setRenderHint(QPainter::Antialiasing);
    auto project = [&](V3 point) {
        auto v = view.vp * glm::vec4(point, 1.f);
        if (v.w <= 0)
            return QPointF(-10000, -10000);
        return QPointF((1 + v.x / v.w) * .5 * view.width(), (1 - v.y / v.w) * .5 * view.height());
    };
    QFont font = p.font();
    font.setPixelSize(12);
    p.setFont(font);
    QList<QRectF> labels;
    auto caption = [&](QPointF at, QString text, QColor accent, QPixmap pic = {}) {
        if (text.isEmpty() || labels.size() > 120)
            return;
        text = p.fontMetrics().elidedText(text.simplified(), Qt::ElideRight, 132);
        auto width = p.fontMetrics().horizontalAdvance(text) + (pic.isNull() ? 16 : 42);
        QRectF box(at.x() - width * .5, at.y() - 29, width, 23);
        if (!view.rect().intersects(box.toRect()) ||
            std::ranges::any_of(labels, [&](QRectF r) { return r.intersects(box); }))
            return;
        labels.append(box);
        p.setBrush(QColor(21, 27, 34, 218));
        p.setPen(QPen(accent, 1));
        p.drawRoundedRect(box, 5, 5);
        if (!pic.isNull()) {
            p.drawPixmap(box.topLeft() + QPointF(5, 1), pic.scaled(21, 21, Qt::KeepAspectRatio));
            box.adjust(25, 0, 0, 0);
        }
        p.setPen(Qt::white);
        p.drawText(box, Qt::AlignCenter, text);
    };
    auto show = [&](const Tag &entities, Pos delta, QColor color) {
        for (const auto &obj : entities.list) {
            auto cell = entityCell(obj);
            if (!cell || (view.cut && cell->y + delta.y > view.planeOrigin.y))
                continue;
            const auto &v = obj.at(obj.at("Pos").type ? "Pos" : "pos").list;
            V3 base = V3(*cell + delta) + .5f;
            if (v.size() == 3 && v.front().type == 6)
                base = V3(delta) + V3(v[0].asDouble(), v[1].asDouble(), v[2].asDouble());
            auto screen = project(base);
            if (!view.rect().adjusted(-100, -100, 100, 100).contains(screen.toPoint()))
                continue;
            p.setPen(QPen(color, 2));
            p.setBrush(QColor(19, 31, 37, 180));
            p.drawEllipse(screen, 4, 4);
            QString id = obj.text("id").section(':', -1);
            auto text = id;
            QPixmap pic;
            if (id == "text_display")
                text = obj.text("text");
            if (id == "item_display")
                text = obj.at("item").text("id").section(':', -1);
            if (id == "block_display") {
                text = obj.at("block_state").text("Name").section(':', -1);
                if (blockRegistry().contains(text))
                    pic = view.assets.icon(block(text));
            }
            if (id == "armor_stand") {
                auto top = project(base + V3(0, obj.value("Small") ? 1.f : 1.9f, 0));
                if (QLineF(top, screen).length() > 24) {
                    auto mid = screen + (top - screen) * .68;
                    p.drawLine(screen, top);
                    p.drawLine(mid - QPointF(8, 0), mid + QPointF(8, 0));
                    p.drawEllipse(top, 5, 5);
                    screen = top;
                }
            }
            caption(screen, id == "text_display" ? text : text.replace('_', ' '), color, pic);
        }
    };
    if (view.detailLabels && view.survey && view.showTerrain)
        show(view.survey->terrain.entities, {}, QColor("#b7bdc7"));
    if (view.w.extensions.contains("Notes")) {
        try {
            for (const auto &[box, text] : reviewPins(view.w)) {
                if (view.cut && box.lo.y > view.planeOrigin.y)
                    continue;
                auto point = project(V3(box.lo) + .5f);
                if (!view.rect().contains(point.toPoint()))
                    continue;
                QColor color("#ffdc8d");
                p.setPen(QPen(color, 2));
                p.drawEllipse(point, 4, 4);
                caption(point, "Review   ·   " + text.simplified().left(52), color);
            }
        } catch (const std::exception &) {
            // A malformed note is reported by the review dialog. Keep rendering the design.
        }
    }
    if (view.detailLabels)
        show(view.w.entities, {}, QColor("#6de5c1"));
    if (view.tool == Tool::Paste && view.over)
        show(view.clipboard.entities, view.focus, QColor("#ffc067"));
    if (!view.detailLabels) {
        p.restore();
        return;
    }
    for (const auto &[key, chunk] : view.w.chunks)
        for (const auto &[i, tile] : chunk->tiles) {
            if (labels.size() > 120)
                break;
            auto cell = key * 16 + local(i);
            if (view.cut && cell.y > view.planeOrigin.y)
                continue;
            auto at = project(V3(cell) + .5f);
            if (!view.rect().contains(at.toPoint()) ||
                QLineF(at, project(V3(cell) + .5f + view.up)).length() < 20)
                continue;
            QString text;
            QPixmap image;
            const auto &lines = tile.at("front_text").at("messages").list;
            for (const auto &line : lines)
                if (!line.str.isEmpty() || !line.text("text").isEmpty()) {
                    text = line.type == 8 ? line.str : line.text("text");
                    break;
                }
            if (tile.at("Items").type)
                text = QString("%1 stacks").arg(tile.at("Items").list.size());
            if (tile.at("patterns").type) {
                text = QString("%1 layers").arg(tile.at("patterns").list.size());
                const auto &layers = tile.at("patterns").list;
                QString key = "StrataBanner/" + view.assets.packHash + "/" + QString::number(chunk->cells[i]);
                for (int k = 0; k < std::min<int>(6, layers.size()); ++k)
                    key += "/" + layers[k].text("pattern") + "/" + layers[k].text("color");
                if (!QPixmapCache::find(key, &image)) {
                    image = QPixmap::fromImage(banner(view.assets, chunk->cells[i], tile));
                    QPixmapCache::insert(key, image);
                }
            }
            caption(at, text, QColor("#dfbd83"), image);
        }
    p.restore();
}
