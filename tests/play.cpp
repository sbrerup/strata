#include "editor.h"
#include <QTest>
#include <iostream>

namespace {
void check(bool pass, const QString &label) {
    if (!pass)
        fail("Play check failed: " + label);
}
} // namespace

void playUiChecks(Editor &e) {
    auto v = e.v;
    auto &play = e.play;
    auto key = [&](Qt::Key key) { QTest::keyClick(v, key); };
    auto capture = [&](QString name) {
        QCoreApplication::processEvents();
        auto img = v->grabFramebuffer();
        check(!img.isNull() && img.width() >= e.width(), "full-width play viewport");
        QPainter p(&img);
        e.hotbar->render(&p, e.hotbar->pos(), {}, QWidget::DrawChildren);
        p.end();
        check(img.save("build/" + name + ".png"), "save " + name);
        return img;
    };
    auto target = v->target;
    auto count = e.w.count;
    key(Qt::Key_F6);
    check(play.active() && !play.paused && v->play == &play, "F6 shortcut");
    auto first = capture("play");
    check(!play.paused && e.hotbar->isVisible() && e.floatBox->isHidden() && !e.search->isVisible(),
          "immersive play layout");
    auto eye = v->eye;
    QTest::keyPress(v, Qt::Key_A);
    check(QTest::qWaitFor([&] { return glm::distance(eye, v->eye) > .06f; }, 700), "live movement timer");
    QTest::keyRelease(v, Qt::Key_A);
    check(first != v->grabFramebuffer(), "camera changes scene");
    // Editor shortcuts must not steal Ctrl+D from the player or turn E into Erase.
    bool inventory = false;
    QTimer::singleShot(0, &e, [&] {
        if (auto dialog = qobject_cast<QDialog *>(QApplication::activeModalWidget())) {
            inventory = dialog->objectName() == "buildInventory" && play.paused;
            dialog->reject();
        }
    });
    key(Qt::Key_E);
    check(inventory && !play.paused && v->tool == Tool::Build, "inventory releases and restores controls");
    bool sensitivity = false;
    QTimer::singleShot(0, &e, [&] {
        if (auto dialog = qobject_cast<QDialog *>(QApplication::activeModalWidget())) {
            sensitivity = play.paused && dialog->findChild<QSlider *>();
            dialog->reject();
        }
    });
    key(Qt::Key_F7);
    check(sensitivity && !play.paused && v->cursor().shape() == Qt::BlankCursor,
          "resume with hidden cursor after tuning mouse sensitivity");
    QTest::keyPress(v, Qt::Key_Control);
    QTest::keyPress(v, Qt::Key_D, Qt::ControlModifier);
    auto before = v->eye;
    play.advance(.15f);
    QTest::keyRelease(v, Qt::Key_D, Qt::ControlModifier);
    QTest::keyRelease(v, Qt::Key_Control);
    check(glm::dot(v->eye - before, v->right) > .5f && play.active(), "strafe while sprinting");
    key(Qt::Key_Escape);
    check(play.active() && play.paused && v->cursor().shape() == Qt::ArrowCursor && e.floatBox->isHidden() &&
              QWidget::mouseGrabber() != v,
          "Escape releases the pointer without leaving Play");
    capture("play-paused");
    key(Qt::Key_Escape);
    check(play.active() && !play.paused && v->cursor().shape() == Qt::BlankCursor, "Escape resumes Play");
    key(Qt::Key_F6);
    QCoreApplication::processEvents();
    check(!play.active() && v->freeCam && e.w.count == count && v->target == target &&
              e.floatBox->isVisible() && e.search->isVisible(),
          "F6 restores the original editor");
    auto project = e.w;
    auto center = v->rect().center();
    v->locate(center);
    auto indicated = v->hit;
    key(Qt::Key_F6);
    check(indicated.found && play.target.valid && play.target.cell == indicated.p, "jump to hovered block");
    key(Qt::Key_F6);
    e.load(World{});
    key(Qt::Key_F6);
    auto grid = capture("play-grid");
    check(play.target.valid && !play.target.id, "aim at empty grid");
    auto cell = play.target.cell + play.target.normal;
    check(play.placement.p == cell && play.placement.id == v->selected && play.preview.size() == 1,
          "grid previews exactly one equipped block");
    QTest::mouseClick(v, Qt::RightButton);
    check(e.w.get(cell) && e.w.count == 1, "right click adds one block");
    check(play.placed.contains(cell) && play.previewStrength() < .25f,
          "the next preview yields to the placed block");
    check(grid != capture("play-block"), "new block rendered");
    play.advance(.2f);
    check(play.placed.empty() && play.previewStrength() < .5f && play.showingPlacement(),
          "stationary Play preview keeps the completed block visible");
    capture("play-settled");
    auto yaw = v->yaw;
    v->angle(yaw + .035f, v->pitch);
    play.aim();
    check(play.previewStrength() == 1, "turning restores preview strength");
    v->angle(yaw, v->pitch);
    play.aim();
    QTest::mouseClick(v, Qt::LeftButton);
    check(!play.chips.empty() && !e.w.count, "break feedback starts on commit");
    play.advance(.065f);
    capture("play-break");
    play.advance(.35f);
    check(play.chips.empty(), "break feedback clears");
    QTest::keyClick(v, Qt::Key_Z, Qt::ControlModifier);
    key(Qt::Key_F6);
    check(!play.active() && e.w.get(cell), "F6 returns with edits");
    const auto bar = e.hotbar->items;
    e.load({});
    e.w.put({}, block("stone_bricks"));
    e.use(block("oak_door"));
    key(Qt::Key_F6);
    auto stand = [&](V3 feet, float pitch) {
        play.player.feet = feet;
        play.player.velocity = {};
        v->angle(0, pitch);
        play.aim();
    };
    stand({.5f, 2, .7f}, 1.5707f);
    check(!play.placement.id && play.placement.issue.contains("Step"), "preview blocked by body");
    capture("play-blocked");
    stand({.5f, 1, 3.75f}, .46f);
    e.use(block("red_bed"));
    check(play.preview.size() == 2, "plan a bed at standing height");
    capture("play-bed");
    e.use(block("oak_door"));
    check(play.preview.size() == 2, "plan a door at standing height");
    capture("play-pair");
    QTest::mouseClick(v, Qt::RightButton);
    play.advance(.24f);
    stand({.5f, 1, 3.75f}, .2f);
    check(play.usingBlock, "door can be used");
    capture("play-door");
    key(Qt::Key_F6);
    e.hotbar->items = bar;
    e.use(bar[e.slot]);
    e.load(std::move(project));
    QCoreApplication::processEvents();
    std::cout << "Play passed · movement, inventory, targeted entry, blank grid, placement and return\n";
}

void testPlay(Editor &e) {
    auto v = e.v;
    auto &play = e.play;
    auto &w = e.w;
    auto bar = e.hotbar->items;
    auto slot = e.slot;
    auto key = [&](Qt::Key key, Qt::KeyboardModifiers mods = {}) { QTest::keyClick(v, key, mods); };
    auto click = [&](Qt::MouseButton button) { QTest::mouseClick(v, button); };
    auto at = [&](V3 feet, float pitch = 0.f) {
        play.player.feet = feet;
        play.player.velocity = {};
        v->angle(0, pitch);
        play.aim();
    };
    auto stone = block("stone"), gold = block("gold_block");
    QTemporaryDir tmp;
    check(tmp.isValid(), "project directory");
    auto path = tmp.filePath("play.strata");
    // Approach the sample build from Free cam. Walk up the entrance
    // steps, through the door and back to the editor without teleporting.
    e.load(sample());
    v->resize(760, 560);
    check(v->freeCam && e.freeCamAction->isChecked(), "Free cam is the initial camera");
    e.playAction->trigger();
    check(!play.player.flying, "start on the ground");
    auto walk = [&](float t) {
        QTest::keyPress(v, Qt::Key_W);
        play.advance(t);
        QTest::keyRelease(v, Qt::Key_W);
        play.advance(.25f);
    };
    walk(.45f);
    QTest::keyPress(v, Qt::Key_Space);
    play.advance(.09f);
    QTest::keyRelease(v, Qt::Key_Space);
    walk(1.58f);
    check(base(nameOf(play.target.id)) == "minecraft:spruce_door", "approach mill entrance");
    click(Qt::RightButton);
    walk(1.35f);
    check(play.player.feet.z < 2 && play.player.feet.y == 6, "climb entrance steps and pass open door");
    key(Qt::Key_F6);
    check(!play.active() && v->freeCam && stateDefaults(w.get({-5, 6, 2})).value("open") == "true",
          "editor sees open door");
    e.load({}, path);
    v->layer(-3, true);
    v->setPlane(2, true);
    e.chooseTool(Tool::Line);
    v->anchor = Pos(15);
    v->radius = 3;
    v->mirrorX = v->mirrorZ = true;
    v->pairBlocks = v->connectBlocks = false;
    auto selection = w.selection = Box({0, 0, 0}, {3, 3, 3});
    auto oldTarget = v->target;
    auto oldPitch = v->pitch;
    auto oldYaw = v->yaw;
    auto oldDistance = v->distance;
    e.playAction->trigger();
    check(play.active() && !v->ortho && !v->cut && !v->freeCam && play.player.flying && !e.modified(),
          "enter from clipped elevation");
    check(play.target.valid && !play.target.id && play.target.cell.y == -4, "floor follows horizontal depth");
    key(Qt::Key_G);
    check(!play.target.valid && !w.count, "hide floor without changing the world");
    key(Qt::Key_G);
    key(Qt::Key_9);
    check(e.slot == 8 && v->selected == bar[8], "number selects the shared slot");
    auto point = v->rect().center();
    QWheelEvent wheel(point, v->mapToGlobal(point), {}, {0, -120}, {}, {}, Qt::NoScrollPhase, false);
    QApplication::sendEvent(v, &wheel);
    check(e.slot == 0 && v->selected == bar[0], "wheel wraps from last to first");
    QWheelEvent pixels(point, v->mapToGlobal(point), {0, 60}, {}, {}, {}, Qt::ScrollUpdate, false);
    QApplication::sendEvent(v, &pixels);
    check(e.slot == 8, "pixel-only trackpad scroll");
    key(Qt::Key_1);
    bool inventory = false;
    QTimer::singleShot(0, &e, [&] {
        auto d = QApplication::activeModalWidget();
        auto search = d ? d->findChild<QLineEdit *>("buildSearch") : nullptr;
        if (search) {
            inventory = play.paused;
            QTest::keyClicks(search, "gold block");
            QTest::keyClick(search, Qt::Key_Return);
        } else if (d)
            d->close();
    });
    key(Qt::Key_E);
    check(inventory && !play.paused && v->selected == gold && e.hotbar->items[0] == gold, "equip and resume");
    at({.5f, -3, 3.5f}, .48f);
    auto cell = play.target.cell + play.target.normal;
    click(Qt::RightButton);
    check(w.count == 1 && w.get(cell) == gold && e.modified() && !w.active && w.selection == selection &&
              play.target.id == gold,
          "place from the crosshair with brush and symmetry suspended");
    key(Qt::Key_2);
    click(Qt::MiddleButton);
    check(e.slot == 0 && v->selected == gold && w.count == 1, "pick finds an existing slot");
    auto motion = e.findChild<QAction *>("reduceMotion");
    check(motion && play.swing > 0, "edit sends immediate feedback");
    motion->trigger();
    click(Qt::LeftButton);
    check(w.count == 0 && !w.active && !play.swing && play.chips.empty() && play.placed.empty(),
          "instant break in reduced motion mode");
    motion->trigger();
    key(Qt::Key_Z, Qt::ControlModifier);
    check(w.get(cell) == gold && play.active() && play.target.id == gold, "undo while playing");
    key(Qt::Key_Y, Qt::ControlModifier);
    check(!w.count && !play.target.id, "redo refreshes the aim");
    key(Qt::Key_Z, Qt::ControlModifier);
    key(Qt::Key_S, Qt::ControlModifier);
    check(!e.modified() && play.active() && loadFile(path).get(cell) == gold, "save and reload a live edit");
    auto start = v->eye;
    auto forward = v->forward;
    auto look = [&](qreal x, qreal y) {
        auto pos = point + QPointF(x, y);
        QMouseEvent move(QEvent::MouseMove, pos, v->mapToGlobal(pos), Qt::NoButton, {}, {});
        QApplication::sendEvent(v, &move);
    };
    for (int i = 1; i <= 20; ++i)
        look(i * .5, i * -.5);
    check(std::abs(v->yaw + .014f) < .00001f && std::abs(v->pitch - .466f) < .00001f,
          "twenty half-pixel events turn exactly ten pixels");
    look(0, 0);
    check(std::abs(v->yaw) < .00001f && std::abs(v->pitch - .48f) < .00001f,
          "one reverse movement returns to the original aim");
    auto edge = v->width() * .4;
    look(edge, 0);
    look(edge + 4, 0); // Still at the edge while the warp is queued.
    QCoreApplication::processEvents();
    look(1, 0); // The next real movement arrives with the warp.
    check(std::abs(v->yaw + .0014 * (edge + 5)) < .00001, "no double turn or snap during recentering");
    look(0, 0);
    look(-edge - 4, 0);
    QCoreApplication::processEvents();
    look(0, 0);
    // Consecutive fast turns can land at the same window coordinate even
    // though the pointer has crossed the center between the two events.
    for (int direction : {1, -1}) {
        for (int i = 0; i < 4; ++i) {
            look(direction * edge, 0);
            QCoreApplication::processEvents();
        }
        double travel = direction == 1 ? 4 * edge : 0;
        check(std::abs(v->yaw + .0014 * travel) < .00001, "continuous turns across repeated recenters");
    }
    look(34, 20);
    check(glm::distance(v->eye, start) < .001f && glm::dot(v->forward, forward) < .999f &&
              std::abs(v->yaw + .0476f) < .00001f && std::abs(v->pitch - .508f) < .00001f,
          "relative look at half speed without holding a button");
    auto aimedEye = v->eye;
    bool tuned = false;
    QTimer::singleShot(0, &e, [&] {
        if (auto dialog = qobject_cast<QDialog *>(QApplication::activeModalWidget())) {
            if (auto percent = dialog->findChild<QSpinBox *>()) {
                tuned = play.paused && percent->value() == 50;
                percent->setFocus();
                percent->selectAll();
                QTest::keyClicks(percent, "25");
                QTest::keyClick(percent, Qt::Key_Return);
            }
            if (dialog->isVisible())
                dialog->reject();
        }
    });
    key(Qt::Key_F7);
    check(tuned && !play.paused && v->mouseSensitivity == 25, "F7 changes sensitivity and resumes play");
    check(v->eye == aimedEye && !e.modified(), "sensitivity leaves the camera and project unchanged");
    look(34, 20);
    check(std::abs(v->yaw + .0714f) < .00001f && std::abs(v->pitch - .522f) < .00001f,
          "adjusted turn speed applies to the next relative move");
    QTest::keyPress(v, Qt::Key_W);
    play.advance(.12f);
    check(v->eye.z < start.z && std::abs(v->eye.y - start.y) < .001f, "W moves horizontally");
    QFocusEvent lost(QEvent::FocusOut);
    QApplication::sendEvent(v, &lost);
    start = v->eye;
    play.advance(.2f);
    click(Qt::LeftButton);
    check(!play.paused && v->eye == start && w.count == 1, "stop on blur and consume resume click");
    play.advance(.2f);
    check(v->eye == start, "no stuck movement after focus loss");
    QTest::keyRelease(v, Qt::Key_W);
    key(Qt::Key_F);
    check(!play.player.flying, "switch to walking");
    QTest::keyPress(v, Qt::Key_Space);
    play.advance(.18f);
    check(play.player.feet.y > -2.1f, "jump");
    QTest::keyRelease(v, Qt::Key_Space);
    key(Qt::Key_Space);
    check(play.player.flying, "double jump toggles flight");
    QTest::keyPress(v, Qt::Key_W);
    auto pauseEye = v->eye;
    key(Qt::Key_Escape);
    play.advance(.2f);
    check(play.active() && play.paused && v->eye == pauseEye && play.player.flying, "Escape pauses flight");
    key(Qt::Key_Return);
    play.advance(.2f);
    check(!play.paused && v->eye == pauseEye, "resume without stale movement");
    QTest::keyRelease(v, Qt::Key_W);
    key(Qt::Key_Escape);
    key(Qt::Key_F6);
    check(v->mouseSensitivity == 25, "sensitivity follows the player back to the editor");
    v->mouseSensitivity = View::defaultSensitivity;
    check(!play.active() && v->ortho && v->cut && v->planeAxis == 2 && v->target == oldTarget &&
              v->pitch == oldPitch && v->yaw == oldYaw && v->distance == oldDistance &&
              v->tool == Tool::Line && v->anchor == Pos(15) && v->radius == 3 && v->mirrorX && v->mirrorZ &&
              !v->connectBlocks && !v->pairBlocks && w.selection == selection && v->selected == gold,
          "return to the same tools, pending line, selection, clip and projection");
    key(Qt::Key_Z, Qt::ControlModifier);
    check(!w.count && e.modified(), "editor can undo a saved play edit");

    World row;
    row.put({0, 1, 0}, stone);
    row.put({0, 1, -3}, gold);
    e.load(std::move(row));
    v->setFreeCam(true);
    v->angle(0, 0);
    v->target = {.5f, 1.62f, 5.5f - v->distance};
    v->camera();
    auto nearEye = v->eye;
    e.playAction->trigger();
    check(glm::distance(v->eye, nearEye) < .001f, "nearby Free cam viewpoint carries into Play");
    e.use(stone);
    check(play.target.cell == Pos(0, 1, 0) && play.target.normal == Pos(0, 0, 1), "nearest accessible face");
    QTest::mousePress(v, Qt::RightButton);
    for (int i = 0; i < 10; ++i)
        play.advance(.1f);
    QTest::mouseRelease(v, Qt::RightButton);
    check(w.count == 6 && w.get({0, 1, 4}) == stone && !w.get({0, 1, 5}) && w.history.size() == 4,
          "hold to build toward player and stop at body");
    QTest::mousePress(v, Qt::LeftButton);
    for (int i = 0; i < 15; ++i)
        play.advance(.1f);
    QTest::mouseRelease(v, Qt::LeftButton);
    check(w.count == 1 && !play.target.valid && w.get({0, 1, -3}) == gold, "repeated break stops at reach");
    key(Qt::Key_F6);
    check(v->freeCam && !play.active(), "restore free cam");

    e.load({});
    e.playAction->trigger();
    e.use(block("oak_slab"));
    at({.5f, 2, .5f}, 1.5707f);
    click(Qt::RightButton);
    check(play.target.id && play.target.point.y == .5f, "aim at actual half-height slab surface");
    check(play.placement.p == Pos{} && stateDefaults(play.placement.id).value("type") == "double",
          "predict in-place merge");
    click(Qt::RightButton);
    check(w.count == 1 && stateDefaults(w.get({})).value("type") == "double", "merge slab");
    e.use(block("oak_door"));
    at({.5f, 2, .7f}, 1.5707f);
    check(!play.placement.id && play.placement.issue.contains("Step") && play.preview.empty(),
          "warn before placing a second half across the player");
    click(Qt::RightButton);
    check(w.count == 1, "reject door whose upper half would trap player");
    at({.5f, 3, .5f}, 1.5707f);
    check(play.preview.size() == 2 && play.preview.contains({0, 2, 0}), "preview both halves");
    click(Qt::RightButton);
    check(w.count == 3 && stateDefaults(w.get({0, 2, 0})).value("half") == "upper", "pair in one click");
    at({.5f, 1, 3.5f});
    check(play.usingBlock && play.preview.empty(), "door presents the use action");
    QTest::keyPress(v, Qt::Key_Shift);
    check(!play.usingBlock, "Shift updates placement hint without mouse movement");
    QTest::keyRelease(v, Qt::Key_Shift);
    check(play.usingBlock, "release restores use action");
    click(Qt::RightButton);
    check(stateDefaults(w.get({0, 1, 0})).value("open") == "true" &&
              stateDefaults(w.get({0, 2, 0})).value("open") == "true" && !play.target.valid,
          "swing both halves out of the way");
    key(Qt::Key_Z, Qt::ControlModifier);
    click(Qt::LeftButton);
    check(w.count == 1 && !w.get({0, 2, 0}), "break whole door from top");
    check(!play.chips.empty(), "break cues use the removed material");
    auto chip = play.chips.front();
    play.advance(.04f);
    check(!play.chips.empty() && play.chips.front().velocity.y < chip.velocity.y &&
              play.chips.front().position != chip.position,
          "motion under gravity");
    key(Qt::Key_Z, Qt::ControlModifier);
    check(w.count == 3 && play.chips.empty(), "undo both halves together");
    w.put({0, 1, 0}, 0);
    play.aim();
    check(play.usingBlock && play.placement.issue.contains("Repair"), "identify incomplete door before use");
    click(Qt::RightButton);
    check(w.count == 2 && !w.active && stateDefaults(w.get({0, 2, 0})).value("open") == "false",
          "using an incomplete door does not start an edit");
    e.load({});
    check(!play.active() && v->freeCam && !w.count, "load stops Play and keeps the editor camera mode");

    World terrain, site;
    terrain.put({}, stone);
    attachSite(site, terrain, {});
    e.load(std::move(site));
    e.playAction->trigger();
    at({.5f, 0, 3.5f}, .33f);
    bool prompted = false;
    QTimer::singleShot(0, &e, [&] {
        if (auto dialog = qobject_cast<QDialog *>(QApplication::activeModalWidget())) {
            prompted = play.paused && dialog->objectName() == "siteReview";
            dialog->reject();
        }
    });
    click(Qt::LeftButton);
    check(prompted && w.intent.empty() && v->visibleBlock({}) == stone && !w.revision && !w.active,
          "canceling survey excavation leaves project intact");
    play.leave();
    World protectedSite;
    attachSite(protectedSite, terrain, {});
    protectSite(protectedSite, {{0, 0, 1}, {0, 0, 1}}, true);
    e.load(std::move(protectedSite));
    e.playAction->trigger();
    e.use(gold);
    at({.5f, 0, 3.5f}, .33f);
    check(play.preview.empty() && play.placement.issue.contains("protected"),
          "suppress placement ghost over protected cells");
    click(Qt::RightButton);
    check(!w.count && !w.active && !w.revision && e.toast->text().contains("protected"),
          "protected site change rolls back");
    play.leave();
    v->radius = 0;
    v->pairBlocks = v->connectBlocks = true;
    e.hotbar->items = bar;
    e.slot = slot;
    e.use(bar[slot]);
    e.load({});
}
