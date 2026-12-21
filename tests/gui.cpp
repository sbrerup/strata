#include "editor.h"
#include "district.h"
#include "revisions.h"
#include "reconcile.h"
#include "phases.h"
#include <QTest>
#include <iostream>
void tutorialRoom(Editor &, const QDir &);
void tutorialRoof(Editor &, const QDir &);
void tutorialShop(Editor &, const QDir &);
void placementChecks(Editor &);
void workplaneChecks(Editor &);
void architectureChecks(Editor &);
void workflowChecks(Editor &, QString);
void assistUiChecks(Editor &);
void playUiChecks(Editor &);
void uxChecks(Editor &);
void placementTimings(Editor &);

void detailPanelChecks(Editor &, World *);

namespace {
void furnishedShop(Editor &e) {
    auto check = [](bool pass, QString name) {
        if (!pass)
            fail("Shop rendering failed · " + name);
    };
    World fixture;
    detailPanelChecks(e, &fixture);
    check(fixture.count == 66 && fixture.entities.list.size() == 8, "rotated and duplicated fixture");
    e.load(std::move(fixture));
    auto &view = *e.v;
    auto &w = e.w;
    QScopedValueRollback shadow(view.shadows, false), grid(view.grid, false), ortho(view.ortho, true);
    view.angle(-2.0f, .53f);
    view.fit(false);
    auto approved = view.renderImage();
    check(!approved.isNull() && approved.save("build/shop.png"), "clean capture");
    // A shadow, caption or changing camera must not be enough to pass this check.
    auto delta = [&](const QImage &frame) {
        int count = 0;
        for (int y = 0; y < approved.height(); y++)
            for (int x = 0; x < approved.width(); x++)
                count += approved.pixel(x, y) != frame.pixel(x, y);
        return count;
    };
    auto original = w.entities;
    for (int i = 0; i < 8; i++) {
        w.entities.list.erase(w.entities.list.begin() + i);
        int pixels = delta(view.renderImage());
        check(pixels > 8, QString("object %1 · %2 changed pixels").arg(i).arg(pixels));
        w.entities = original;
    }
    w.entities.list.front()["equipment"].fields.erase("head");
    check(delta(view.renderImage()) > 8, "equipped helmet");
    w.entities = original;
    w.entities.list[1]["transformation"]["scale"].list[1] = Tag::real(1.5f);
    check(delta(view.renderImage()) > 8, "local scale");
    w.entities = original;
    w.entities.list[1]["Rotation"].list[0] = Tag::real(22.f);
    check(delta(view.renderImage()) > 8, "display yaw");
    w.entities = original;
    for (Pos p : {Pos(13, 1, 1), Pos(13, 1, 2)}) {
        auto tile = *w.tile(p);
        w.begin("Hide tile details");
        auto empty = Tag{};
        w.put(p, w.get(p), &empty);
        w.commit();
        int pixels = delta(view.renderImage());
        check(pixels > 4, QString("sign or banner at %1 · %2 changed pixels").arg(coords(p)).arg(pixels));
        w.undo();
        check(*w.tile(p) == tile, "restore tile");
    }
    check(!delta(view.renderImage()), "stable restored image");
    bool previewSeen = false;
    QTimer::singleShot(0, &e, [&] {
        auto dialog = qobject_cast<QDialog *>(QApplication::activeModalWidget());
        if (!dialog)
            return;
        auto mode = dialog->findChild<QComboBox *>("timeOfDay");
        auto buttons = dialog->findChild<QDialogButtonBox *>();
        if (mode && buttons) {
            mode->setCurrentIndex(1);
            buttons->button(QDialogButtonBox::Apply)->click();
            previewSeen = true;
        } else
            dialog->reject();
    });
    view.clientPreview();
    check(previewSeen && view.night, "night control");
    auto night = view.renderImage();
    check(delta(night) > approved.width() * approved.height() / 2 && night.save("build/shop-night.png"),
          "night capture");
    bool warning = false;
    QTimer::singleShot(0, &e, [&] {
        auto dialog = qobject_cast<QDialog *>(QApplication::activeModalWidget());
        if (!dialog)
            return;
        auto note = dialog->findChild<QLabel *>("previewNotes");
        warning = note && note->text().contains("Night") && note->text().contains("approximate");
        dialog->reject();
    });
    showRevisions(e);
    check(warning, "approval includes rendering limitations");
    auto revision = checkpoint(e, "Night", true);
    view.night = false;
    recallView(e, revision);
    check(view.night && night == view.renderImage(), "night checkpoint");
    view.night = false;
    QTemporaryDir tmp;
    QString pack = tmp.filePath("local.zip");
    auto archive = zip_open(pack.toUtf8(), ZIP_CREATE, nullptr);
    check(archive, "create local pack");
    QByteArray data;
    QBuffer buffer(&data);
    buffer.open(QIODevice::WriteOnly);
    QImage color(16, 16, QImage::Format_RGB32);
    color.fill(Qt::cyan);
    check(color.save(&buffer, "PNG"), "make test texture");
    check(zip_file_add(archive, "pack.mcmeta", zip_source_buffer(archive, "{}", 2, 0), 0) >= 0 &&
              zip_file_add(archive, "assets/minecraft/textures/item/apple.png",
                           zip_source_buffer(archive, data.constData(), data.size(), 0), 0) >= 0 &&
              !zip_close(archive),
          "finish pack");
    e.assets.setPack(pack);
    check(delta(view.renderImage()) > 8 && !e.assets.packHash.isEmpty(), "resource pack override");
    e.assets.setPack({});
    check(!delta(view.renderImage()), "restore client resources");
    view.angle(-2.22f, .45f);
    view.target = {12.85f, 1.5f, 3.1f};
    view.distance = 7.8f;
    view.shadows = true;
    auto detail = view.renderImage();
    check(detail.save("build/shop-detail.png"), "detail capture");
    auto &arm = w.entities.list.front()["Pose"]["LeftArm"] = Tag::array(5);
    arm.list = {Tag::real(-89), Tag::real(20), Tag::real(0)};
    // Change the visible second copy too.
    w.entities.list[4]["Pose"] = w.entities.list.front().at("Pose");
    check(detail != view.renderImage(), "stand pose");
    w.entities = original;
    view.night = true;
    auto dark = view.renderImage();
    check(dark.save("build/shop-detail-night.png"), "detail night");
    // Sample a neighboring floor cell, not the light source itself.
    auto clip = view.vp * glm::vec4(11.5f, 1, 2.5f, 1);
    auto x = int((1 + clip.x / clip.w) * dark.width() / 2);
    auto y = int((1 - clip.y / clip.w) * dark.height() / 2);
    w.begin("Light the shop");
    w.put({11, 1, 3}, block("torch"));
    w.commit();
    auto lit = view.renderImage();
    check(lit.pixelColor(x, y).red() > dark.pixelColor(x, y).red(), "nearby light at night");
    view.night = false;
    e.load({});
    w.put({0, 0, 0}, block("stone"));
    view.angle(.3f, .23f);
    view.target = V3(.5f);
    view.distance = 4.f;
    auto empty = view.renderImage();
    Tag hanging;
    hanging["TileX"] = 0;
    hanging["TileY"] = 0;
    hanging["TileZ"] = 1;
    hanging["id"] = QString("minecraft:item_frame");
    hanging["Facing"] = Tag::scalar(1, 3);
    hanging["Item"]["id"] = QString("minecraft:apple");
    w.entities.list.push_back(hanging);
    auto framed = view.renderImage();
    check(!framed.isNull() && framed != empty, "item frame");
    w.entities.list.front()["ItemRotation"] = Tag::scalar(1, 2);
    check(framed != view.renderImage(), "frame rotation");
    hanging["id"] = QString("minecraft:painting");
    hanging["Facing"] = Tag::scalar(1, 0);
    hanging["variant"] = QString("minecraft:kebab");
    w.entities.list.front() = hanging;
    auto art = view.renderImage();
    check(art != framed && art != empty, "painting");
    std::cout
        << "Shop preview passed · 8 visible objects, sign, pattern, equipment, transforms, pack and night\n";
    e.load({});
}
} // namespace

namespace {
// Exercise real layouts (including their smaller variants) without flashing
// a procession of windows on the desktop or changing the user's settings. On
// Windows, closing a visible one also hands the keyboard to another program.
struct HiddenDialogs : QObject {
    bool eventFilter(QObject *obj, QEvent *event) override {
        if (event->type() == QEvent::Polish)
            if (auto dialog = qobject_cast<QDialog *>(obj))
                dialog->setAttribute(Qt::WA_DontShowOnScreen);
        return false;
    }
};
} // namespace

int guiChecks(Editor &e) {
    HiddenDialogs guard;
    qApp->installEventFilter(&guard);
    // This test window never maps to the user's desktop.
    QT_WARNING_PUSH
    QT_WARNING_DISABLE_DEPRECATED
    QApplication::setActiveWindow(&e);
    QT_WARNING_POP
    e.v->setFocus();
    QCoreApplication::processEvents();
    auto &w = e.w;
    auto v = e.v;
    auto check = [](bool pass, QString what) {
        if (!pass)
            fail("UI check failed: " + what);
    };
    auto key = [&](Qt::Key key, Qt::KeyboardModifiers mods = {}) { QTest::keyClick(v, key, mods); };
    auto click = [&](QPoint p) { QTest::mouseClick(v, Qt::LeftButton, {}, p); };
    auto capture = [&] {
        QCoreApplication::processEvents();
        return v->grabFramebuffer();
    };
    try {
        check(v->isValid(), "OpenGL context");
        check(e.assets.catalog.size() > 1200, "client registry");
        check(v->freeCam && e.freeCamAction->isChecked() && !v->ortho, "Free cam is the default");
        if (QCoreApplication::arguments().contains("--placement-timings")) {
            placementTimings(e);
            return 0;
        }
        if (QCoreApplication::arguments().contains("--ux-check")) {
            uxChecks(e);
            return 0;
        }
        if (QCoreApplication::arguments().contains("--assist-check")) {
            assistUiChecks(e);
            return 0;
        }
        playUiChecks(e);
        if (QCoreApplication::arguments().contains("--play-check"))
            return 0;
        if (QCoreApplication::arguments().contains("--tutorial-images")) {
            QDir output("build/tutorial");
            check(output.mkpath("."), "tutorial image directory");
            auto guide = e.findChild<QAction *>("builderTutorial");
            check(guide, "Help menu tutorial");
            auto initialCount = w.count;
            auto initialSelection = w.selection;
            guide->trigger();
            auto panel = e.findChild<QDockWidget *>("tutorialDock");
            check(panel && panel->isVisible(), "tutorial panel");
            auto chapter = panel->findChild<QComboBox *>("tutorialLesson");
            auto title = panel->findChild<QLabel *>("tutorialTitle");
            auto picture = panel->findChild<QPushButton *>("tutorialImage");
            auto back = panel->findChild<QPushButton *>("tutorialBack");
            auto next = panel->findChild<QPushButton *>("tutorialNext");
            check(chapter && chapter->count() == 4 && picture && title && next && back && !back->isEnabled(),
                  "tutorial navigation");
            QCoreApplication::processEvents();
            check(e.grab().save("build/tutorial-panel.png"), "tutorial panel capture");
            bool enlarged = false;
            QTimer::singleShot(0, &e, [&] {
                if (auto dialog = qobject_cast<QDialog *>(QApplication::activeModalWidget())) {
                    enlarged = dialog->windowTitle().contains("stone room");
                    dialog->reject();
                }
            });
            picture->click();
            check(enlarged, "enlarge tutorial image");
            chapter->setCurrentIndex(1);
            back->click();
            check(chapter->currentIndex() == 0 && title->text() == "Count and save", "previous lesson");
            next->click();
            panel->close();
            guide->trigger();
            check(panel->isVisible() && title->text() == "Find the source", "resume tutorial");
            chapter->setCurrentIndex(0);
            int images = 0;
            for (int step = 0; step < 21; ++step) {
                check(panel->isVisible() && !title->text().isEmpty(), "tutorial step");
                if (!picture->isHidden()) {
                    ++images;
                    check(!picture->icon().isNull(), "embedded tutorial image");
                }
                next->click();
            }
            QCoreApplication::processEvents();
            check(!panel->isVisible() && images == 16 && w.count == initialCount &&
                      w.selection == initialSelection && !e.modified(),
                  "finish tutorial without changing document");
            tutorialRoom(e, output);
            tutorialShop(e, output);
            tutorialRoof(e, output);
            auto waterfront = e.findChild<QAction *>("exampleWaterfront");
            check(waterfront, "Waterfront tutorial starter");
            waterfront->trigger();
            bool tested = false;
            QTimer::singleShot(0, &e, [&] {
                auto d = qobject_cast<QDialog *>(QApplication::activeModalWidget());
                if (!d)
                    return;
                auto table = d->findChild<QTableWidget *>("districtTable");
                auto ladders = d->findChild<QCheckBox *>("districtLadders");
                auto preview = d->findChild<QPushButton *>("districtPreview");
                auto trace = d->findChild<QPushButton *>("districtTrace");
                if (table && table->rowCount() == 52 && ladders && preview && trace) {
                    table->setCurrentCell(12, 2);
                    table->scrollToItem(table->item(12, 2), QAbstractItemView::PositionAtCenter);
                    auto access = [&](QString label) {
                        return table->item(12, 4)->text() == "Clear" && table->item(12, 5)->text() == label;
                    };
                    tested = access("Reachable") && d->grab().save(output.filePath("access.png"));
                    ladders->click();
                    preview->click();
                    tested &= access("Blocked");
                    ladders->click();
                    preview->click();
                    tested &= access("Reachable");
                    trace->click();
                }
                if (d->isVisible())
                    d->reject();
            });
            showDistrict(e);
            check(tested && !v->routePath.empty() && !e.modified(), "Waterfront tutorial access");
            auto route = e.grab();
            QPainter overlay(&route);
            overlay.translate(v->mapTo(&e, QPoint(0, 0)));
            v->paintOverlay(overlay);
            overlay.end();
            check(route.save(output.filePath("route.png")), "Waterfront route capture");
            std::cout << "Room, shop, cottage and Waterfront tutorials passed\n";
            return 0;
        }
        auto corner = v->rect().center();
        check(v->trace(corner).found, "initial picking ray");
        key(Qt::Key_N, Qt::ControlModifier);
        check(!w.count && v->freeCam, "blank new project keeps Free cam");
        auto start = corner + QPoint(13, 15);
        auto end = start + QPoint(90, 35);
        check(!capture().isNull(), "empty grid");
        QTest::mouseClick(v, Qt::RightButton, {}, start);
        check(w.count == 1, "place one block");
        check(v->trace(start).found, "pick placed block");
        key(Qt::Key_2);
        auto id = e.hotbar->items[1];
        key(Qt::Key_P);
        click(start);
        check(w.get(v->hit.p) == id, "paint");
        key(Qt::Key_E);
        click(start);
        check(w.count == 0, "erase");
        key(Qt::Key_Z, Qt::ControlModifier);
        check(w.count == 1, "undo");
        key(Qt::Key_Y, Qt::ControlModifier);
        check(w.count == 0, "redo");
        v->selected = block("oak_fence");
        w.begin("Connection");
        v->modify({0, 0, 0}, v->selected);
        v->modify({1, 0, 0}, v->selected);
        w.commit();
        check(properties(nameOf(w.get({}))).value("east") == "true", "fence connects");
        w.undo();
        v->selected = id;
        // Back away from the close starting view for a multi-cell box and a separate paste.
        v->distance = 32;
        key(Qt::Key_U);
        v->heightBlocks = 5;
        click(start);
        click(end);
        std::cout << "box " << w.count << " (" << dims(w.bounds().size()).toStdString() << ") tool "
                  << int(v->tool) << "\n";
        check(w.count > 5 && w.bounds().size().y == 5, "two-point box");
        auto n = w.count;
        key(Qt::Key_A, Qt::ControlModifier);
        check(w.selection && w.selection->volume() == n, "select all");
        key(Qt::Key_C, Qt::ControlModifier);
        check(qint64(v->clipboard.blocks.size()) == n, "copy");
        key(Qt::Key_PageUp, Qt::AltModifier);
        check(w.bounds().lo.y == 1 && w.count == n, "move up");
        auto before = w.bounds().size();
        key(Qt::Key_R);
        check(w.bounds().size().z == before.x, "rotate");
        key(Qt::Key_V, Qt::ControlModifier);
        check(v->tool == Tool::Paste, "paste tool");
        v->locate(start);
        check(!capture().isNull(), "paste preview");
        click(start - QPoint(250, 20));
        check(w.count == 2 * n, "stamp clipboard");
        key(Qt::Key_Escape);
        key(Qt::Key_Escape);
        check(!w.selection && v->freeCam && e.freeCamAction->isChecked(),
              "deselect without leaving Free cam");
        key(Qt::Key_Y);
        check(v->cut, "layer clip");
        key(Qt::Key_Y);
        e.search->setText("spruce stairs");
        check(!e.library->items.empty(), "block search");
        e.search->setText("");
        for (auto id : e.assets.catalog) {
            auto &m = e.assets.get(id);
            check(!m.faces.empty(), "block model " + nameOf(id));
            auto tile = e.assets.icon(id).toImage();
            int visible = 0;
            for (int y = 0; y < tile.height(); ++y)
                for (int x = 0; x < tile.width(); ++x)
                    visible += qAlpha(tile.pixel(x, y)) > 32;
            check(visible >= 100, "visible block icon " + nameOf(id));
        }
        std::cout << e.assets.catalog.size() << " models / " << e.assets.textures.size() << " textures\n";
        key(Qt::Key_N, Qt::ControlModifier);
        QElapsedTimer clock;
        clock.start();
        Id s = block("stone"), b = block("bricks");
        w.begin("Large build");
        shape({Pos(-80, 0, -80), Pos(79, 79, 79)}, Tool::Box, false,
              [&](Pos p) { w.put(p, p.y % 2 ? s : b); });
        w.commit();
        qint64 created = clock.elapsed();
        v->reset();
        auto frame = capture();
        qint64 shown = clock.elapsed();
        check(w.count == 2048000, "two million blocks");
        check(v->trace(corner).found, "large ray");
        QTemporaryDir tmp;
        for (auto suffix : {"bp", "litematic", "strata"}) {
            auto path = tmp.path() + "/large." + suffix;
            writeFile(w, path, w.bounds());
            auto loaded = loadFile(path);
            check(loaded.count == w.count && loaded.bounds().size() == w.bounds().size() &&
                      loaded.get({10, 3, -11}) == s,
                  "large file " + QString(suffix));
        }
        std::cout << "2,048,000 blocks: build " << created << "ms, render and capture " << shown - created
                  << "ms, all round trips " << clock.elapsed() - shown << "ms\n";
        w.undo();
        check(!w.count, "large undo");
        w.undo(true);
        check(w.count == 2048000, "large redo");
        furnishedShop(e);
        workplaneChecks(e);
        placementChecks(e);
        architectureChecks(e);
        assistUiChecks(e);
        workflowChecks(e, "build");
        auto openExample = [&](QString name) {
            auto action = e.findChild<QAction *>(name);
            check(action, "Example menu");
            action->trigger();
            check(e.projectPath.isEmpty() && !e.modified(), "examples open as fresh copies");
            QCoreApplication::processEvents();
        };
        openExample("exampleAssist");
        check(w.count == 3903 && w.selection && w.extensions.contains("Assist"), "editable Assist example");
        openExample("exampleCourt");
        check(w.count == 873 && w.parts.first().copies.size() == 3 && w.selection == w.parts.first().source,
              "agent-built courtyard with one editable arch and three rotations");
        check(e.grab().save("build/agent-court.png"), "capture linked court");
        openExample("exampleCottage");
        check(w.count == 273 && w.selection == w.parts.first().source, "example ready to edit");
        check(!e.toast->isVisible() && e.info->text().isEmpty(), "clear status from the previous project");
        key(Qt::Key_Slash);
        e.search->setText("oak stairs");
        QTest::keyClick(e.search, Qt::Key_Return);
        check(e.v->selected == block("oak_stairs") && w.selection == w.parts.first().source,
              "choose roof material without losing the source");
        e.search->clear();
        openExample("exampleViaduct");
        check(w.selection && e.sidebarPages->currentIndex() == 1, "viaduct source preselected");
        auto picture = v->renderImage();
        check(!picture.isNull() && picture.save("build/viaduct.png"), "render viaduct");
        for (auto ext : {"strata", "litematic", "bp"})
            writeFile(w, QString("build/viaduct.") + ext, w.bounds(), picture);
        auto partsView = e.grab();
        QPainter overlay(&partsView);
        overlay.translate(v->mapTo(&e, QPoint(0, 0)));
        v->paintOverlay(overlay);
        overlay.end();
        check(partsView.save("build/parts.png"), "capture linked spans");
        std::cout << "Linked viaduct: " << w.count << " blocks\n";
        openExample("exampleShop");
        auto crews = readPhases(w);
        check(w.count == 68 && w.entities.list.size() == 8 && v->cut && v->planeOrigin.y == 63 &&
                  crews.rows.size() == 2 && auditPhases(w, crews).ready(crews) && reconcileSite(w).approved,
              "recalled approval, protected survey and two crews");
        check(v->renderImage().save("build/shop-order.png"), "shop example");
        key(Qt::Key_J);
        check(v->tool == Tool::Detail, "direct furniture shortcut");
        openExample("exampleWaterfront");
        check(w.count == 113149 && v->survey && v->survey->terrain.count == w.count,
              "waterfront approval and survey");
        check(v->renderImage().save("build/waterfront.png"), "waterfront preview");
        openExample("exampleMill");
        check(w.title == "Briarwind Mill" && !w.selection, "reopen mill");
        if (QCoreApplication::arguments().contains("--benchmark-site")) {
            auto measure = [&](World project, const char *label) {
                e.load(std::move(project));
                v->fit(true);
                QList<qint64> locate, draw;
                auto bounds = v->survey->terrain.bounds();
                int y = std::max(bounds.hi.y, w.bounds().hi.y) + 1;
                for (int i = 0; i < 38; ++i) {
                    QElapsedTimer clock;
                    clock.start();
                    v->locate(corner + QPoint(i, 0));
                    auto input = clock.nsecsElapsed();
                    w.begin("Benchmark");
                    w.put({bounds.lo.x + 16 + i, y, bounds.lo.z + 12}, block("dirt"));
                    e.finishEdit();
                    clock.restart();
                    auto frame = v->renderImage();
                    auto elapsed = clock.nsecsElapsed();
                    check(!frame.isNull(), "survey capture");
                    if (i >= 3) {
                        locate << input;
                        draw << elapsed;
                    }
                }
                std::sort(locate.begin(), locate.end());
                std::sort(draw.begin(), draw.end());
                std::cout << label << ", 35 frames, median pointer hit test and hover " << locate[17] / 1e6
                          << " ms, render and readback " << draw[17] / 1e6 << " ms\n";
            };
            World terrain, site;
            Id dirt = block("dirt");
            Box({}, {511, 31, 511}).each([&](Pos p) { terrain.put(p, dirt); });
            attachSite(site, terrain, {});
            measure(std::move(site), "8,388,608 surveyed blocks");
            measure(loadFile(":/trials/waterfront.strata"), "Waterfront");
        }
        std::cout << "UI checks passed\n";
        return 0;
    } catch (const std::exception &ex) {
        std::cerr << ex.what() << std::endl;
        return 1;
    }
}
