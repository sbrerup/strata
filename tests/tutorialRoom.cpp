#include "editor.h"
#include "planning.h"
#include <QTest>

void tutorialRoom(Editor &e, const QDir &output) {
    auto check = [](bool pass, QString name) {
        if (!pass)
            fail("Room tutorial · " + name);
    };
    auto &w = e.w;
    auto v = e.v;
    e.load(World{});
    QScopedValueRollback ortho(v->ortho, true), night(v->night, false), shadows(v->shadows, true);
    auto key = [&](Qt::Key k) { QTest::keyClick(v, k); };
    auto material = [&](QString name, Id id) {
        key(Qt::Key_Slash);
        e.search->setText(name);
        QTest::keyClick(e.search, Qt::Key_Return);
        check(v->selected == id, "pick " + name);
    };
    auto select = [&](Box area, bool capture = false) {
        bool accepted = false;
        QTimer timer;
        timer.setSingleShot(true);
        QObject::connect(&timer, &QTimer::timeout, [&] {
            auto d = qobject_cast<QDialog *>(QApplication::activeModalWidget());
            if (!d)
                return;
            auto grid = d->findChild<QGridLayout *>();
            auto ok = d->findChild<QPushButton *>("export");
            if (d->objectName() == "boundsDialog" && grid && ok && ok->text() == "Select") {
                for (int i = 0; i < 3; ++i)
                    for (int row : {1, 2}) {
                        auto item = grid->itemAtPosition(row, i + 1);
                        auto field = item ? qobject_cast<QSpinBox *>(item->widget()) : nullptr;
                        if (!field) {
                            d->reject();
                            return;
                        }
                        field->setValue(row == 1 ? area.lo[i] : area.hi[i]);
                    }
                accepted = !capture || d->grab().save(output.filePath("bounds.png"));
                ok->click();
            } else
                d->reject();
        });
        timer.start(0);
        key(Qt::Key_N);
        check(accepted && w.selection == area, "select " + dims(area.size()));
    };

    material("stone bricks", block("stone_bricks"));
    select({{}, {8, 4, 6}}, true);
    for (auto action : e.findChildren<QAction *>())
        if (action->text() == "Shell selection") {
            action->trigger();
            break;
        }
    check(w.count == 210 && !w.get({4, 1, 5}), "hollow shell");
    // Keep the camera fixed across both images so the openings are easy to compare.
    v->angle(.36f, .29f);
    key(Qt::Key_F);
    check(v->renderImage().save(output.filePath("shell.png")), "shell image");

    key(Qt::Key_F2);
    e.layer->setFocus();
    e.layer->selectAll();
    QTest::keyClick(e.layer, Qt::Key_3);
    QTest::keyClick(e.layer, Qt::Key_Escape);
    key(Qt::Key_Y);
    check(v->planeOrigin.y == 3 && v->cut && w.count == 210, "cutaway at Y = 3");
    key(Qt::Key_Y);
    key(Qt::Key_Home);
    check(!v->cut, "restore full model");
    v->angle(.36f, .29f);
    key(Qt::Key_F);
    select({{4, 1, 6}, {4, 2, 6}});
    key(Qt::Key_Delete);
    check(w.count == 208 && !w.get({4, 1, 6}) && !w.get({4, 2, 6}), "doorway");
    material("glass", block("glass"));
    for (int x : {1, 6}) {
        Box window({x, 2, 6}, {x + 1, 3, 6});
        select(window);
        key(Qt::Key_G);
        window.each([&](Pos p) { check(w.get(p) == block("glass"), "glazed window"); });
    }
    key(Qt::Key_Escape);
    auto counts = planMaterials(w, w.bounds()).blocks;
    check(!w.selection && w.count == 208 && counts.value("minecraft:stone_bricks") == 200 &&
              counts.value("minecraft:glass") == 8,
          "whole room quantities");
    check(v->renderImage().save(output.filePath("room.png")), "room image");
    e.search->clear();
    e.load(World{});
}
