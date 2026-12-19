#include "editor.h"
#include "partspanel.h"
#include <QTest>

void editorSafetyChecks(Editor &e) {
    auto check = [](bool ok, const char *why) {
        if (!ok)
            fail(QString("Editor safety check failed: ") + why);
    };
    auto &w = e.w;
    auto v = e.v;
    auto stone = block("stone"), gold = block("gold_block");
    QTemporaryDir tmp;
    check(tmp.isValid(), "temporary directory");
    auto path = tmp.filePath("stroke.strata");
    e.load(World{}, path);
    e.use(stone, false);
    v->radius = 0;
    if (!v->isVisible())
        v->resize(580, 530);
    v->setPlane(1, true);
    v->target = {.5f, .5f, .5f};
    auto point = v->rect().center();
    QTest::mousePress(v, Qt::RightButton, {}, point);
    check(v->dragging && w.active && w.count == 1, "start a brush stroke");
    check(e.save() && !v->dragging && !w.active && !e.modified(), "save commits the stroke");
    QTest::mouseRelease(v, Qt::RightButton, {}, point);
    check(!e.modified() && w.history.size() == 1, "release does not commit twice");
    w.undo();
    check(e.modified() && !w.count && loadFile(path).count == 1, "undo diverges from disk");
    w.undo(true);
    check(!e.modified(), "redo restores the saved revision");
    QTest::mousePress(v, Qt::RightButton, {}, point);
    e.confirm(); // Test mode suppresses the confirmation dialog.
    check(e.modified() && !v->dragging && !w.active, "finish the stroke before checking for unsaved work");
    QTest::mouseRelease(v, Qt::RightButton, {}, point);

    e.load(World{});
    Box first({}, {}), second({1, 0, 0}, {1, 0, 0});
    w.put(first.lo, stone);
    w.put(second.lo, gold);
    w.parts = {{"A", first, {}}, {"B", second, {}}};
    e.showParts();
    e.partsPanel->choose(0);
    auto tree = e.partsPanel->findChild<QTreeWidget *>("partsTree");
    auto forget = e.partsPanel->findChild<QPushButton *>("forgetPart");
    check(tree && forget && forget->isEnabled(), "part controls");
    forget->click();
    check(w.parts.size() == 1 && w.parts.first().name == "B" && w.selection == first &&
              !tree->currentItem() && !forget->isEnabled() && w.count == 2,
          "forgetting A does not select B");
    w.undo();
    e.updateUi(true);
    check(tree->currentItem() && tree->currentItem()->text(0) == "A", "undo restores the selected part");

    e.load(World{});
    Box hidden({0, 1, 0}, {0, 1, 0});
    w.put(first.lo, stone);
    w.put(hidden.lo, gold);
    e.setSelection(first);
    e.selectionOp(0);
    e.setSelection(hidden);
    v->layer(0, true);
    bool prompted = false;
    QTimer cancel;
    cancel.setSingleShot(true);
    QObject::connect(&cancel, &QTimer::timeout, [&] {
        if (auto dialog = qobject_cast<QDialog *>(QApplication::activeModalWidget())) {
            prompted = dialog->objectName() == "hiddenEditDialog";
            dialog->reject();
        }
    });
    cancel.start(0);
    e.selectionOp(1);
    check(prompted && v->clipboard.blocks.at({}) == stone && w.get(hidden.lo) == gold && !w.revision,
          "canceling cut preserves both world and clipboard");
    v->layer(0, false);
    e.selectionOp(1);
    check(v->clipboard.blocks.at({}) == gold && !w.get(hidden.lo), "successful cut replaces clipboard");
    w.undo();
    check(w.get(hidden.lo) == gold && w.count == 2, "undo successful cut");

    e.load(World{});
    w.put(first.lo, stone);
    e.setSelection(first);
    e.chooseTool(Tool::Build);
    v->setPlane(2, true);
    v->target = V3(.5f);
    auto freeCam = e.freeCamAction;
    auto cameraMenu = e.cameraButton->findChild<QMenu *>();
    check(cameraMenu && cameraMenu->actions().contains(freeCam) && freeCam->isCheckable(), "free cam action");
    check(cameraMenu->actions().contains(e.sensitivityAction) && v->mouseSensitivity == 50,
          "camera menu offers sensitivity at half the original speed");
    auto orbit = [&](int percent, float rate) {
        v->mouseSensitivity = percent;
        auto pivot = v->target;
        auto end = point + QPoint(100, -25);
        QTest::mousePress(v, Qt::MiddleButton, {}, point);
        QTest::mouseMove(v, end);
        QTest::mouseRelease(v, Qt::MiddleButton, {}, end);
        check(v->target == pivot && std::abs(v->yaw + rate * 100) < .00001f &&
                  std::abs(v->pitch + rate * 25) < .00001f,
              "mouse sensitivity scales both orbit axes around the same pivot");
        v->angle(0, 0);
    };
    orbit(100, .008f);
    orbit(10, .0008f);
    orbit(50, .004f);
    QTest::mousePress(v, Qt::MiddleButton, {}, point);
    auto subpixel = point + QPointF(.5, -.5);
    QMouseEvent fine(QEvent::MouseMove, subpixel, v->mapToGlobal(subpixel), Qt::NoButton, Qt::MiddleButton,
                     {});
    QApplication::sendEvent(v, &fine);
    check(std::abs(v->yaw + .002f) < .00001f && std::abs(v->pitch + .002f) < .00001f,
          "fractional motion is symmetric");
    QTest::mouseRelease(v, Qt::MiddleButton, {}, point);
    check(std::abs(v->yaw) < .00001f && std::abs(v->pitch) < .00001f,
          "the final orbit position includes a coalesced release");
    freeCam->trigger();
    check(v->freeCam && freeCam->isChecked() && !v->ortho, "enter perspective free cam");
    auto key = [&](Qt::Key k, Qt::KeyboardModifiers mods = {}) { QTest::keyClick(v, k, mods); };
    auto click = [&] { QTest::mouseClick(v, Qt::LeftButton, {}, point); };
    key(Qt::Key_2);
    check(e.slot == 1 && v->selected == e.hotbar->items[1] && v->freeCam, "hotbar in free cam");
    e.use(gold, false);
    auto end = point + QPoint(40, 20);
    QTest::keyPress(v, Qt::Key_Up);
    QTest::mousePress(v, Qt::RightButton, {}, point);
    QTest::mouseMove(v, end);
    QTest::mouseRelease(v, Qt::RightButton, {}, end);
    check(v->freeCam && v->fly.isActive() && !w.active && w.history.size() == 1 && w.count > 2 &&
              w.get({0, 0, 1}) == gold,
          "drag builds one stroke while flying");
    QTest::keyRelease(v, Qt::Key_Up);
    key(Qt::Key_Z, Qt::ControlModifier);
    check(w.count == 1 && v->freeCam, "undo free cam stroke");
    key(Qt::Key_Y, Qt::ControlModifier);
    check(w.get({0, 0, 1}) == gold && v->freeCam, "redo free cam stroke");
    key(Qt::Key_E);
    click();
    check(v->freeCam && v->tool == Tool::Erase && !w.get({0, 0, 1}) && w.get({}) == stone,
          "erase the targeted block in free cam");
    key(Qt::Key_Z, Qt::ControlModifier);
    key(Qt::Key_Z, Qt::ControlModifier);
    key(Qt::Key_L);
    click();
    check(v->anchor && v->freeCam, "start a line in free cam");
    key(Qt::Key_Escape);
    check(!v->anchor && v->freeCam, "cancel line without leaving free cam");
    key(Qt::Key_B);
    auto target = v->target;
    key(Qt::Key_Right, Qt::AltModifier);
    check(v->freeCam && v->tool == Tool::Build && v->target == target && w.selection == second &&
              w.get(second.lo) == stone,
          "Alt and arrows move the selection instead of the camera");
    key(Qt::Key_Z, Qt::ControlModifier);

    v->camera();
    auto startEye = v->eye, startRight = v->right;
    key(Qt::Key_Right, Qt::ControlModifier);
    v->camera();
    check(glm::distance(startEye, v->eye) < .001f && glm::dot(v->forward, startRight) > 0,
          "Ctrl and arrows turn in place");
    auto forward = v->forward;
    auto yaw = v->yaw, pitch = v->pitch;
    QTest::mousePress(v, Qt::MiddleButton, {}, point);
    QTest::mouseMove(v, end);
    QTest::mouseRelease(v, Qt::MiddleButton, {}, end);
    v->camera();
    check(glm::distance(startEye, v->eye) < .001f && glm::distance(forward, v->forward) > .01f &&
              std::abs(v->yaw - yaw + .07f) < .00001f && std::abs(v->pitch - pitch - .035f) < .00001f,
          "free cam looks around in place at half speed on both axes");
    auto eye = v->eye;
    QWheelEvent wheel(point, v->mapToGlobal(point), {}, {0, 120}, {}, {}, Qt::NoScrollPhase, false);
    QApplication::sendEvent(v, &wheel);
    v->camera();
    check(glm::dot(v->eye - eye, v->forward) > 0, "free cam scrolls forward");
    auto fly = [&](Qt::Key key, V3 direction) {
        auto start = v->eye;
        QTest::keyClick(v, key);
        v->camera();
        check(glm::dot(glm::normalize(v->eye - start), direction) > .99f, "free cam movement direction");
    };
    v->angle(v->yaw, 1.2f);
    v->camera();
    V3 level(v->right.z, 0, -v->right.x);
    fly(Qt::Key_Up, level);
    fly(Qt::Key_W, level);
    fly(Qt::Key_Left, -v->right);
    fly(Qt::Key_PageDown, {0, -1, 0});
    fly(Qt::Key_PageUp, {0, 1, 0});
    fly(Qt::Key_Space, {0, 1, 0});
    fly(Qt::Key_Shift, {0, -1, 0});
    check(!v->space && !v->pan && !v->erasing && !v->fly.isActive(), "vertical flight releases cleanly");
    QTest::mousePress(v, Qt::RightButton, Qt::AltModifier, point);
    auto beforeRise = v->target;
    key(Qt::Key_E, Qt::AltModifier);
    QTest::mouseRelease(v, Qt::RightButton, Qt::AltModifier, point);
    check(v->target.y > beforeRise.y && w.count == 1 && v->tool == Tool::Build,
          "rise while looking with Alt");
    QTest::keyPress(v, Qt::Key_Right);
    QTest::mouseClick(v, Qt::MiddleButton, {}, point);
    target = v->target;
    check(QTest::qWaitFor([&] { return v->target != target; }, 500), "flight continues after mouse release");
    QFocusEvent lost(QEvent::FocusOut);
    QApplication::sendEvent(v, &lost);
    check(v->held.isEmpty() && !v->fly.isActive(), "focus loss stops flying");
    QTest::keyRelease(v, Qt::Key_Right);
    QTest::keyPress(v, Qt::Key_Up);
    QTest::keyClick(v, Qt::Key_Escape);
    check(v->freeCam && freeCam->isChecked() && !w.selection, "Escape deselects and keeps Free cam active");
    w.selection = first;
    freeCam->trigger();
    QKeyEvent repeat(QEvent::KeyPress, Qt::Key_Up, {}, {}, true);
    QApplication::sendEvent(v, &repeat);
    QTest::keyRelease(v, Qt::Key_Up);
    check(!v->freeCam && !freeCam->isChecked() && v->tool == Tool::Build && w.selection == first &&
              !w.revision && !w.active && w.count == 1,
          "free cam preserves the tool, selection and world");
    QTest::keyClick(v, Qt::Key_Right);
    check(w.selection == second && w.get(second.lo) == stone, "arrows move the selection after free cam");
    freeCam->trigger();
    e.load(World{});
    auto grid = v->trace(point);
    check(v->freeCam && grid.valid && grid.p == Pos{} && std::abs(v->eye.y - 1.62f) < .001f &&
              glm::distance(grid.point, v->eye) < 5.5f,
          "new grids start at player height, within reach of the origin");
    World single;
    single.put({}, stone);
    e.load(std::move(single));
    auto face = v->trace(point);
    check(face.found && glm::distance(face.point, v->eye) < 5.5f, "a small build opens within reach");
    e.chooseTool(Tool::Paint);
    v->locate(point);
    QTest::keyPress(v, Qt::Key_Q);
    check(v->erasing && !v->fly.isActive(), "Q enables erasing with Paint without moving the camera");
    QTest::keyRelease(v, Qt::Key_Q);
    check(!v->erasing, "Q release restores Paint");
    e.load({});
    auto settings = [&](int speed, int angle, bool apply) {
        bool seen = false;
        QTimer::singleShot(0, &e, [&] {
            if (auto d = qobject_cast<QDialog *>(QApplication::activeModalWidget())) {
                auto movement = d->findChild<QSpinBox *>("flightSpeed");
                auto lens = d->findChild<QSpinBox *>("fieldOfView");
                if (movement && lens) {
                    seen = true;
                    movement->setValue(speed);
                    lens->setValue(angle);
                }
                d->done(apply ? QDialog::Accepted : QDialog::Rejected);
            }
        });
        e.sensitivityAction->trigger();
        check(seen, "camera settings include flight speed and field of view");
    };
    settings(12, 48, true);
    settings(34, 72, false);
    check(v->flightSpeed == 12 && v->fieldOfView == 48 && !e.modified(), "camera changes only on Apply");
    auto scrollSpeed = [&](int delta) {
        QWheelEvent adjust(point, v->mapToGlobal(point), {}, {0, delta}, {}, Qt::ControlModifier,
                           Qt::NoScrollPhase, false);
        QApplication::sendEvent(v, &adjust);
    };
    target = v->target;
    scrollSpeed(60);
    scrollSpeed(60);
    check(v->target == target && v->flightSpeed == 13, "fine scroll changes speed without moving");
    scrollSpeed(-120);
    for (float distance : {5.f, 250.f}) {
        v->distance = distance;
        QTest::keyPress(v, Qt::Key_W);
        QTest::keyPress(v, Qt::Key_Space);
        auto start = v->target;
        v->advanceFlight(.25f);
        QTest::keyRelease(v, Qt::Key_Space);
        QTest::keyRelease(v, Qt::Key_W);
        check(std::abs(glm::distance(start, v->target) - 3.f) < .001f && v->target.y > start.y,
              "diagonal flight uses selected speed regardless of camera distance");
    }
    e.load(World{});
    check(v->freeCam && v->flightSpeed == 12 && v->fieldOfView == 48, "camera choices survive a new project");
    settings(View::defaultFlightSpeed, View::defaultFieldOfView, true);
}
