#include "editor.h"
#include <QTest>

void workplaneChecks(Editor &e) {
    auto check = [](bool pass, QString name) {
        if (!pass)
            fail("Workplane check failed: " + name);
    };
    auto v = e.v;
    auto &w = e.w;
    auto key = [&](Qt::Key k) { QTest::keyClick(v, k); };
    auto click = [&](QPoint p, Qt::KeyboardModifiers modifiers = {}) {
        QTest::mouseClick(v, Qt::LeftButton, modifiers, p);
    };
    auto place = [&](QPoint p, Qt::KeyboardModifiers modifiers = {}) {
        QTest::mouseClick(v, Qt::RightButton, modifiers, p);
    };
    v->setFreeCam(false);
    e.load(World{});
    v->radius = 0;
    v->mirrorX = v->mirrorZ = v->hollow = false;
    e.use(block("stone"), false);
    auto center = QPoint(v->width() / 2, v->height() / 2);

    key(Qt::Key_F5);
    check(v->freeCam && e.cameraButton->text() == "Free cam", "Free cam shortcut");
    key(Qt::Key_Home);
    key(Qt::Key_Escape);
    check(v->freeCam && e.freeCamAction->isChecked(), "reset and idle Escape preserve Free cam");
    // Keep the pointer stationary and advance the same movement used by the flight timer.
    auto strafe = [&] {
        QTest::keyPress(v, Qt::Key_Right);
        v->advanceFlight(.4f);
        QTest::keyRelease(v, Qt::Key_Right);
    };
    QTest::mousePress(v, Qt::RightButton, {}, center);
    strafe();
    QTest::mouseRelease(v, Qt::RightButton, {}, center);
    auto drawn = w.count;
    check(drawn > 1 && w.history.size() == 1, "brush follows camera movement");
    for (auto k : {Qt::Key_A, Qt::Key_C, Qt::Key_V})
        QTest::keyClick(v, k, Qt::ControlModifier);
    auto source = v->focus;
    strafe();
    strafe();
    auto destination = v->previewBox();
    check(v->tool == Tool::Paste && v->over && v->focus != source, "paste preview follows flight");
    click(center);
    check(w.selection == destination && w.count == 2 * drawn, "paste lands at the preview");
    key(Qt::Key_Escape);
    check(v->freeCam && v->tool == Tool::Build, "cancel paste and keep flying");
    key(Qt::Key_F5);
    check(!v->freeCam && !e.freeCamAction->isChecked(), "Free cam toggles off");
    e.load(World{});
    check(!v->freeCam && !e.freeCamAction->isChecked(), "loading keeps the chosen perspective mode");
    key(Qt::Key_F5);
    // A blank front view used to intersect the horizontal grid millions of blocks away.
    key(Qt::Key_F3);
    check(!v->freeCam && v->ortho && v->planeAxis == 2 && e.layer->prefix() == "Z ",
          "Front shortcut leaves free cam");
    key(Qt::Key_BracketRight);
    auto start = v->trace(center);
    check(start.valid && start.p.z == 1 && abs(start.p.x) <= 1 && abs(start.p.y) <= 1,
          "local front intersection");
    place(center);
    check(w.count == 1 && w.get(start.p) && v->trace(center).found, "front placement and picking");
    key(Qt::Key_BracketLeft);
    check(v->trace(center, true).p.z == 0 && v->trace(center).p.z == 1, "target through foreground");
    v->setPlane(1);
    check(!v->trace(center, true).valid && v->trace(center).found, "parallel plane and visible block");
    w.undo();

    for (int axis : {0, 1, 2}) {
        key(axis == 0 ? Qt::Key_F4 : axis == 1 ? Qt::Key_F2 : Qt::Key_F3);
        e.layer->setValue(0);
        place(center);
        key(Qt::Key_BracketLeft);
        auto behind = v->trace(center, true);
        check(behind.valid && behind.p[axis] == -1 && v->trace(center).found, "grid behind foreground");
        place(center, Qt::ControlModifier);
        check(w.count == 2 && w.get(behind.p), "Ctrl-right-click through foreground");
        w.undo();
        w.undo();
        e.layer->setValue(0);
    }

    key(Qt::Key_F4);
    e.layer->setValue(-7);
    check(v->planeAxis == 0 && v->depth() == -7, "Right shortcut");
    e.chooseTool(Tool::Box);
    v->heightBlocks = 3;
    auto end = center + QPoint(100, 84);
    click(center);
    v->locate(end);
    auto box = v->previewBox();
    check(box.lo.x == -7 && box.size().x == 3 && box.size().y > 1 && box.size().z > 1, "right preview");
    click(end);
    check(w.bounds() == box && w.count == box.volume(), "extrude along X");
    w.undo();
    e.chooseTool(Tool::Cylinder);
    v->anchor = Pos(-7, 0, 0);
    v->focus = Pos(-7, 4, 4);
    v->finishShape();
    check(w.count == 63 && !w.get({-6, 0, 0}) && w.get({-5, 2, 0}), "cylinder cross section in YZ");
    w.undo();

    key(Qt::Key_F2);
    e.layer->setValue(1);
    key(Qt::Key_Y);
    key(Qt::Key_F4);
    check(v->cut && v->planeOrigin.y == 1 && e.layer->value() == -7, "independent clip and depth");
    key(Qt::Key_F3);
    check(v->depth() == 0 && v->cut, "remembered front depth");
    auto stone = block("stone"), bricks = block("bricks");
    for (int y = 0; y < 5; ++y)
        w.put({0, y, 0}, stone);
    w.put({1, 0, 0}, stone);
    v->target = {.5f, .5f, .5f};
    e.chooseTool(Tool::Fill);
    e.use(bricks, false);
    Box pillar({0, 0, 0}, {0, 4, 0});
    w.selection = pillar;
    click(center);
    check(w.get({}) == bricks && w.get({0, 1, 0}) == bricks && w.get({0, 2, 0}) == stone &&
              w.get({1, 0, 0}) == stone && w.selection == pillar,
          "fill intersects clip and restores selection");
    w.undo();
    w.selection.reset();
    click(center);
    check(!w.selection && w.get({1, 0, 0}) == bricks && w.get({0, 2, 0}) == stone, "clip without selection");
    v->clipboard.copy(w, pillar);
    e.chooseTool(Tool::Paste);
    auto revision = w.revision;
    click(center + QPoint(100, 0), Qt::ControlModifier);
    check(w.revision == revision && !w.selection, "no paste through clip");

    v->heightBlocks = 1;
    e.load(World{});
    key(Qt::Key_F2);
    v->target = {.5f, .5f, .5f};
    v->mirrorX = v->mirrorZ = true;
    v->mirrorTwice = {1, 0, -1};
    e.use(block("oak_stairs[facing=east,half=top,shape=outer_left]"), false);
    Map<Id> preview;
    v->brushCells({}, v->selected, false, [&](Pos q, Id id) { preview[q] = id; }, true);
    check(w.count == 0 && preview.size() == 4 && preview.contains({1, 0, -1}), "half-step ghosts");
    place(center);
    check(w.count == 4 && properties(nameOf(w.get({1, 0, 0})))["facing"] == "west", "reflected stairs");
    for (auto &[p, id] : preview)
        check(w.get(p) == id, "preview matches committed state");
    w.undo();
    v->mirrorTwice = {};
    place(center);
    check(w.count == 1 && w.get({}) == v->selected, "center block is written once");
    e.load(World{});
    check(!v->cut && !e.cut->isChecked() && !v->mirrorsTool() && v->planeAxis == 1 &&
              v->planeOrigin == Pos(0) && e.layer->value() == 0 && v->ortho && !v->freeCam,
          "new project resets planes and keeps the orthographic camera");
}
