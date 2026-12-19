#include "details.h"
#include "editor.h"
#include <QtEndian>

void detailChecks(Editor &editor) {
    auto check = [](bool ok, const char *why) {
        if (!ok)
            fail(QString("Detail check failed: ") + why);
    };
    auto fixture = [](QString id, double x, double y, double z) {
        Tag e;
        e["id"] = "minecraft:" + id;
        e["Pos"] = Tag::array(6);
        e["Pos"].list = {Tag::dbl(x), Tag::dbl(y), Tag::dbl(z)};
        e["UUID"] = Tag::scalar(11);
        e["UUID"].bytes = QUuid::createUuid().toRfc4122();
        return e;
    };
    Tag sign;
    sign["id"] = QString("minecraft:sign");
    auto &text = sign["front_text"]["messages"] = Tag::array(8);
    text.list = {QString("West gate"), QString(), QString(), QString()};
    sign["back_text"]["messages"] = text;
    sign["front_text"]["has_glowing_text"] = Tag::scalar(1, 1);
    auto oak = block("oak_sign[rotation=4]"), spruce = block("spruce_sign[rotation=4]");
    check(compatibleTile(oak, spruce, &sign) == sign && !compatibleTile(oak, block("mod:oak_sign"), &sign),
          "compatible signs");
    Tag chest;
    chest["id"] = QString("minecraft:chest");
    Tag item;
    item["id"] = QString("minecraft:diamond");
    item["count"] = 4;
    item["Slot"] = Tag::scalar(1, 7);
    chest["Items"] = Tag::array();
    chest["Items"].list.push_back(item);
    auto barrel = compatibleTile(block("chest"), block("barrel"), &chest);
    check(barrel && barrel->text("id") == "minecraft:barrel" && barrel->at("Items") == chest.at("Items") &&
              !compatibleTile(block("chest"), block("hopper"), &chest),
          "compatible storage");
    Pos label{2, 1, 1}, floor{2, 0, 2}, by{10, 0, 0};
    Box room{{0, 0, 0}, {4, 2, 3}};
    auto stand = fixture("armor_stand", 2.5, 1, 2.5);
    World original;
    original.put(label, oak, &sign);
    original.put(floor, block("stone"));
    original.put({0, 0, 0}, block("stone"));
    original.entities.list.push_back(stand);
    editor.load(std::move(original));
    auto &w = editor.w;
    editor.setSelection(room);
    editor.use(block("spruce_sign"), false);
    QTimer::singleShot(0, [&] {
        auto dialog = qobject_cast<QDialog *>(QApplication::activeModalWidget());
        if (!dialog)
            return;
        auto box = dialog->findChild<QComboBox *>();
        if (!box)
            return dialog->reject();
        box->setCurrentIndex(box->findText(nameOf(oak)));
        dialog->accept();
    });
    editor.replace();
    check(w.get(label) == spruce && w.tile(label) && *w.tile(label) == sign,
          "replace material preserves sign");
    editor.move(by);
    check(!w.tile(label) && w.tile(label + by) && w.entities.list.size() == 1 &&
              w.entities.list.front() == shiftedEntity(stand, by),
          "move furniture with room");
    w.undo();
    check(w.entities.list.front() == stand && w.tile(label), "undo movement");
    w.undo(true);
    QTemporaryDir tmp;
    for (QString ext : {"strata", "bp", "litematic"}) {
        auto path = tmp.filePath("room." + ext);
        writeFile(w, path, *w.selection);
        auto opened = loadFile(path);
        auto tile = opened.tile(label + by);
        check(tile && tile->at("front_text") == sign.at("front_text") && opened.get(label + by) == spruce &&
                  opened.entities.list.size() == 1 &&
                  opened.entities.list.front() == shiftedEntity(stand, by),
              "room round trip");
    }

    w.begin("Erase");
    w.put(label + by, 0);
    w.put(floor + by, 0);
    w.put(by, 0);
    auto loss = detailLoss(w);
    check(loss.count() == 2 && loss.cells.contains(label + by) && loss.cells.contains(floor + by),
          "text and entity support protected");
    skipDetailLoss(w, loss);
    check(!detailLoss(w).count() && !w.get(by) && w.tile(label + by) && w.get(floor + by),
          "skip affected cells");
    w.cancel();
    w.begin("Remove entity");
    removeEntities(w, *w.selection);
    loss = detailLoss(w);
    check(loss.removed.size() == 1 && !detailLoss(w, *w.selection).count(), "explicit transfer exemption");
    skipDetailLoss(w, loss);
    check(w.entities == w.active->entities, "restore deleted entity");
    w.cancel();

    w.begin("Peer replaces object");
    w.entities.list.front()["CustomName"] = QString("Changed");
    skipDetailLoss(w, detailLoss(w));
    check(w.entities == w.active->entities && w.entities.list.size() == 1,
          "skip object replacement without duplicating UUID");
    w.cancel();
    auto yaw = Tag::real(-45.f);
    Tag data;
    data["Yaw"] = yaw;
    check(decode(encode(data)) == data, "negative entity angles survive immediate comparison");
    Pattern copy;
    copy.copy(w, *w.selection);
    auto frame = fixture("item_frame", 0.5, 1.5, 0.96875);
    frame["Facing"] = Tag::scalar(1, 2);
    frame["block_pos"] = Tag::scalar(11);
    frame["block_pos"].bytes = QByteArray(12, 0);
    qToBigEndian<qint32>(1, frame["block_pos"].bytes.data() + 4);
    copy.entities.list.push_back(frame);
    copy.transform(Transform::Rotate);
    auto &turned = copy.entities.list.front();
    check(turned.at("Pos").list.front().asDouble() == 1.5 &&
              turned.at("Rotation").list.front() == Tag::real(90),
          "continuous entity rotation");
    World stamped;
    copy.stamp(stamped, {-20, 4, 50});
    auto &framed = stamped.entities.list.at(1);
    check(stamped.entities.list.front().at("UUID") != stand.at("UUID") && framed.value("Facing") == 5 &&
              qFromBigEndian<qint32>(framed.at("block_pos").bytes.constData()) == -17 &&
              entityInside(framed, {{-17, 5, 50}, {-17, 5, 50}}),
          "duplicate UUID and rotate frame anchor");
    copy.entities.list.back()["Leash"]["X"] = 5;
    auto before = copy.entities;
    bool stopped = false;
    try {
        copy.transform(Transform::MirrorZ);
    } catch (const std::runtime_error &) {
        stopped = true;
    }
    check(stopped && copy.entities == before, "unsafe transform stopped before mutation");
    // Mirroring a fractional offset is safe. A point on the very edge of
    // the selected volume must not fall outside the next copy.
    auto edge = Tag::array();
    edge.list.push_back(fixture("armor_stand", 0, 1, .5));
    auto edgeBefore = edge;
    stopped = false;
    try {
        transformEntities(edge, {3, 3, 3}, Transform::MirrorX);
    } catch (const std::runtime_error &) {
        stopped = true;
    }
    check(stopped && edge == edgeBefore, "refuse to strand a boundary pivot");
    editor.load(World{});
}
