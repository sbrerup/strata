#include "editor.h"
#include "assistpanel.h"
#include "assistplanner.h"
#include "buildinventory.h"
#include "partspanel.h"
#include <QTest>
#include <iostream>

namespace {
void require(bool ok, const QString &what) {
    if (!ok)
        fail("UX check failed · " + what);
}
} // namespace

void uxChecks(Editor &e) {
    QDir dir("build/ux");
    require(dir.mkpath("."), "screenshot directory");
    const auto requested = e.size();
    auto v = e.v;
    QStringList problems;
    QSet<QString> captures;
    int dialogs = 0;
    auto save = [&](QString name, QWidget *widget) {
        QCoreApplication::processEvents();
        // Check the actual allocations after layout. Wrapped instructions
        // may fit a dialog's minimum size while losing their last line.
        for (auto item : widget->findChildren<QWidget *>()) {
            if (!item->isVisibleTo(widget) || item->window() != widget->window())
                continue;
            QString text;
            int minimumWidth = 0, minimumHeight = 0;
            if (auto l = qobject_cast<QLabel *>(item); l && !l->text().isEmpty()) {
                text = l->text();
                minimumWidth = l->minimumSizeHint().width();
                minimumHeight = l->wordWrap() ? l->heightForWidth(l->width()) : l->minimumSizeHint().height();
            } else if (auto b = qobject_cast<QAbstractButton *>(item); b && !b->text().isEmpty()) {
                text = b->text();
                minimumWidth = b->minimumSizeHint().width();
                minimumHeight = b->minimumSizeHint().height();
            }
            if (minimumWidth > item->width() + 3 || minimumHeight > item->height() + 3)
                problems << QString("%1 · %2 needs %3 × %4 in %5 × %6")
                                .arg(name, text.simplified().left(45))
                                .arg(minimumWidth)
                                .arg(minimumHeight)
                                .arg(item->width())
                                .arg(item->height());
        }
        auto shot = widget->grab();
        if (widget == &e) {
            QPainter p(&shot);
            p.translate(v->mapTo(&e, QPoint()));
            p.drawImage(QPoint(), v->grabFramebuffer());
            for (auto child : v->findChildren<QWidget *>(Qt::FindDirectChildrenOnly))
                if (child->isVisible())
                    child->render(&p, child->pos(), {}, QWidget::DrawChildren);
            if (v->over && v->cursor().shape() == Qt::BitmapCursor && !v->childAt(v->cursorPos))
                p.drawPixmap(v->cursorPos - v->cursor().hotSpot(), v->cursor().pixmap());
        }
        if (captures.contains(name) || !shot.save(dir.filePath(name + ".png")))
            problems << "Capture failed or repeated · " + name;
        captures.insert(name);
    };
    auto dialog = [&](QString name, auto open) {
        bool seen = false;
        bool valid = true;
        QTimer capture;
        capture.setSingleShot(true);
        QObject::connect(&capture, &QTimer::timeout, [&] {
            auto d = qobject_cast<QDialog *>(QApplication::activeModalWidget());
            if (!d)
                return;
            seen = true;
            ++dialogs;
            auto size = d->minimumSizeHint();
            if (size.width() > 948 || size.height() > 610)
                problems << name + " exceeds the compact dialog area";
            d->resize(d->size().boundedTo(QSize(948, 610)));
            save(name, d);
            if (name == "waterfront-district") {
                auto table = d->findChild<QTableWidget *>("districtTable");
                valid &=
                    table && table->currentItem() &&
                    table->viewport()->rect().contains(table->visualItemRect(table->currentItem()).center());
            }
            if (name == "controls-and-shortcuts") {
                auto input = d->findChild<QLineEdit *>();
                auto table = d->findChild<QTreeWidget *>();
                valid = input && table;
                if (valid) {
                    input->setText("no match here");
                    valid &= !table->isVisible();
                    input->setText("workplane");
                    valid &= table->isVisible() && !table->topLevelItem(0)->isHidden();
                    save("guide-search", d);
                }
            }
            if (name == "sensitivity") {
                auto slider = d->findChild<QSlider *>();
                auto percent = d->findChild<QSpinBox *>();
                auto box = d->findChild<QDialogButtonBox *>();
                valid = slider && percent && box;
                if (valid) {
                    slider->setValue(30);
                    valid &= percent->value() == 30;
                    percent->setValue(100);
                    valid &= slider->value() == 100;
                    for (auto button : box->buttons())
                        if (box->buttonRole(button) == QDialogButtonBox::ResetRole)
                            button->click();
                    valid &= percent->value() == View::defaultSensitivity;
                    QTest::keyClick(slider, Qt::Key_Left);
                    valid &= percent->value() == View::defaultSensitivity - 1;
                }
            }
            if (name == "project") {
                d->findChild<QLineEdit *>()->setText("   ");
                valid &= !d->findChild<QPushButton *>("export")->isEnabled();
            }
            if (name == "state") {
                auto input = d->findChild<QLineEdit *>("blockState");
                auto allow = d->findChild<QCheckBox *>();
                auto apply = d->findChild<QPushButton *>("export");
                auto states = stateCount();
                for (auto value : {"oak_log[", "mod:unknown", "minecraft:air", "oak_log[axis=x,axis=y]"}) {
                    input->setText(value);
                    valid &= !apply->isEnabled();
                }
                input->setText("oak_log[axis=invalid]");
                valid &= allow->isVisible() && !apply->isEnabled();
                save("state-issue", d);
                allow->click();
                valid &= apply->isEnabled();
                input->setText("oak_log[axis=x]");
                valid &= apply->isEnabled() && !allow->isVisible() && !allow->isChecked();
                for (auto combo : d->findChildren<QComboBox *>())
                    if (combo->isVisible() && combo->accessibleName() == "axis")
                        combo->setCurrentText("z");
                valid &= input->text() == "minecraft:oak_log[axis=z]" && stateCount() == states;
            }
            for (auto tabs : d->findChildren<QTabWidget *>())
                if (tabs->isVisible()) {
                    int initial = tabs->currentIndex();
                    for (int i = 0; i < tabs->count(); ++i) {
                        if (i == initial)
                            continue;
                        tabs->setCurrentIndex(i);
                        save(name + "-" + QString::number(i), d);
                    }
                }
            d->reject();
        });
        capture.start(0);
        open();
        require(seen, "open " + name);
        require(valid, "controls in " + name);
    };
    e.resize(980, 670);
    QCoreApplication::processEvents();
    v->fit();
    v->locate(v->rect().center());
    save("compact", &e);
    auto millTitle = e.w.title;
    e.w.title = "West entrance · " + QString(120, 'W') + " · final detailing pass";
    e.updateUi();
    v->layer(-12345678, true);
    e.use(block("waxed_oxidized_cut_copper_stairs"));
    e.notify("The selected block is above the clipped layer. Press Y to show all layers and choose the face "
             "again.");
    save("compact-long", &e);
    require(e.width() == 980 && e.floatBox->geometry().right() < v->width() - 112 &&
                v->rect().contains(e.hotbar->geometry()) && v->rect().contains(e.toast->geometry()) &&
                !e.hotbar->geometry().intersects(e.toast->geometry()),
            "compact controls keep clear of the model tools");
    e.w.title = millTitle;
    e.use(block("grass_block"));
    v->layer(0, false);
    e.toast->hide();
    e.updateUi();
    auto menus = [&](bool selection) {
        int seen = 0;
        for (auto menu : e.findChildren<QMenu *>()) {
            if (menu->title().isEmpty())
                continue;
            if (selection && !QStringList{"Build", "Edit", "Plan", "Export"}.contains(menu->title()))
                continue;
            ++seen;
            menu->setAttribute(Qt::WA_DontShowOnScreen);
            menu->popup(e.mapToGlobal(QPoint(15, 60)));
            auto title = menu->title().toLower().replace(' ', '-');
            save("menu-" + title + (selection ? "-selected" : ""), menu);
            if (title == "build" || title == "edit" || title == "plan")
                for (auto a : menu->actions())
                    if (a->text().startsWith("Copy\t") || a->text().startsWith("Fill selection") ||
                        a->text().startsWith("Save selection as part"))
                        require(a->isEnabled() == selection, "selection scope " + a->text());
            menu->hide();
        }
        require(seen >= (selection ? 4 : 10), "menu coverage");
        v->setFocus();
    };
    menus(false);
    auto active = v->selected;
    auto original = e.hotbar->items;
    e.search->setFocus();
    e.search->setText("stairs oak");
    QTest::keyClick(e.search, Qt::Key_Down);
    require(e.library->highlight == 0 && e.library->items.size() > 1, "search by terms out of order");
    QTest::keyClick(e.library, Qt::Key_Right);
    auto item = e.library->items[1];
    QTest::keyClick(e.library, Qt::Key_F);
    require(e.favs.contains(item) && v->selected == active, "keyboard favorite preserves active block");
    save("keyboard", &e);
    QTest::keyClick(e.library, Qt::Key_F);
    QTest::keyClick(e.library, Qt::Key_Return);
    require(v->selected == item && e.hotbar->items[e.slot] == item, "keyboard equip");
    e.search->clear();
    e.hotbar->items = original;
    e.use(active);
    e.toast->hide();
    for (auto tool : e.tools) {
        tool->click();
        auto name = tool->text().toLower();
        save("tool-" + name, e.sidebarPages);
        require(tool->isChecked() && e.library->height() >= e.library->cell(), name);
    }
    e.chooseTool(Tool::Build);
    e.showParts();
    save("parts-compact", e.sidebarPages);
    e.assistPanel->open();
    save("assist", e.sidebarPages);
    dialog("notes", [&] { e.findChild<QPushButton *>("assistMemory")->click(); });
    dialog("model", [&] { assist::configureModel(&e); });
    e.showParts(false);
    e.findChild<QAction *>("builderTutorial")->trigger();
    save("tutorial", e.findChild<QDockWidget *>("tutorialDock"));
    e.findChild<QDockWidget *>("tutorialDock")->close();
    e.resize(requested);
    QCoreApplication::processEvents();
    World steps;
    for (int x = -4; x <= 4; ++x)
        for (int z = -3; z <= 3; ++z)
            steps.put({x, 0, z}, block("spruce_planks"));
    for (int x = -4; x <= 4; ++x)
        for (int y = 1; y <= 3; ++y)
            steps.put({x, y, -2}, block(std::abs(x) % 4 ? "stone_bricks" : "oak_log"));
    e.load(std::move(steps));
    e.use(block("oak_stairs"));
    v->target = {.5f, 1.65f, -1};
    v->distance = 10;
    v->angle(.47f, .29f);
    auto center = v->rect().center();
    v->locate(center);
    save("face", &e);
    auto plan = v->brushPreview;
    QTest::mousePress(v, Qt::RightButton, {}, center);
    save("press", &e);
    QTest::mouseRelease(v, Qt::RightButton, {}, center);
    require(plan.size() == 1 && e.w.get(plan.begin()->first) == plan.begin()->second, "placed the preview");
    save("placed", &e);
    v->confirmation.invalidate();
    v->fade.stop();
    require(v->previewStrength() < .5f, "a stationary preview leaves the finished stair readable");
    save("settled", &e);
    v->locate(center + QPoint(8, 0));
    require(v->previewStrength() == 1, "moving restores the next preview immediately");
    v->locate(center);
    e.undo();
    e.toast->hide();
    v->confirmation.invalidate();
    v->fade.stop();
    v->aimTool(center, Qt::NoModifier, Qt::LeftButton);
    save("erase", &e);
    v->aimTool(center, Qt::ControlModifier);
    save("grid", &e);
    v->locate(center);
    e.use(block("torch"));
    save("small", &e);
    e.use(block("oak_fence"));
    v->mirrorX = true;
    v->mirrorTwice.x = -2;
    v->refreshHover({});
    save("mirrored", &e);
    v->mirrorX = false;
    e.use(block("oak_door"));
    v->layer(1, true);
    v->target = {.5f, 1, .5f};
    v->locate(center);
    save("blocked", &e);
    v->layer(0, false);
    e.chooseTool(Tool::Box);
    e.use(block("bricks"));
    v->anchor = Pos(0, 1, 0);
    v->locate(v->rect().bottomRight() - QPoint(9, 8));
    save("bounds", &e);
    e.chooseTool(Tool::Build);
    e.use(block("red_bed"));
    v->target = {.5f, 1, 1.5f};
    v->angle(.47f, .65f);
    v->distance = 8;
    v->locate(center);
    require(v->brushPreview.size() == 2, "both bed halves shown");
    save("bed", &e);
    e.load({});
    e.showParts();
    save("parts-empty", e.sidebarPages);
    e.showParts(false);
    save("blank", &e);
    v->locate(v->rect().center());
    save("blank-target", &e);
    e.load(loadFile(":/examples/Gabled Cottage.strata"));
    e.showParts();
    e.partsPanel->choose(0);
    save("parts", &e);
    dialog("pivot", [&] { e.findChild<QPushButton *>("partSettings")->click(); });
    e.showParts(false);
    e.setSelection(e.w.bounds());
    v->clipboard.copy(e.w, *e.w.selection, true);
    menus(true);
    e.use(block("oak_stairs"));
    e.chooseTool(Tool::Paste);
    save("tool-paste", e.sidebarPages);
    dialog("paste", [&] { e.pasteAt(); });
    e.chooseTool(Tool::Build);
    dialog("inventory", [&] { showBuildInventory(e); });
    dialog("state", [&] { e.showStates(); });
    dialog("sensitivity", [&] { QTest::keyClick(v, Qt::Key_F7); });
    require(v->mouseSensitivity == View::defaultSensitivity, "reject sensitivity changes");
    dialog("project", [&] { e.showProperties(); });
    dialog("empty-revisions", [&] {
        for (auto action : e.findChildren<QAction *>())
            if (action->text().startsWith("Review and revisions"))
                action->trigger();
    });
    dialog("mirror", [&] {
        for (auto b : e.sidebarPages->findChildren<QToolButton *>())
            if (b->isVisible() && b->toolTip().startsWith("Set mirror")) {
                b->click();
                break;
            }
    });
    for (const auto &item : QStringList{
             "Selection bounds",     "Move by offset",        "Stack copies",   "Radial copies",
             "Replace material",     "Saved palettes",        "Material mix",   "Resize architecture",
             "Profiles, paths",      "Sculpt terrain",        "Style library",  "Waterfront district",
             "Furnishings",          "Survey and site",       "Material list",  "Check build",
             "Compare alternatives", "Review and revisions",  "Team review",    "Construction phases",
             "Layer guide",          "Construction progress", "Client preview", "Controls and shortcuts"}) {
        auto actions = e.findChildren<QAction *>();
        auto action = std::find_if(actions.begin(), actions.end(),
                                   [&](QAction *a) { return a->text().startsWith(item); });
        require(action != actions.end(), item);
        if (item == "Survey and site")
            e.load(loadFile(":/trials/shop.strata"));
        if (item == "Material list")
            e.load(loadFile(":/examples/Furnished Shop.strata"));
        dialog(item.toLower().replace(' ', '-').remove(','), [&] { (*action)->trigger(); });
    }
    QTemporaryDir leftovers;
    auto project = loadFile(":/examples/Gabled Cottage.strata");
    project.title = "West entrance and " + QString(60, 'W');
    project.extensions["Recovery"]["Path"] =
        leftovers.filePath("A client folder with a long name/Phase two/West entrance.strata");
    writeFile(project, leftovers.filePath("copy.strata"), project.bounds());
    e.recovery = std::make_unique<Recovery>(e, leftovers.path());
    dialog("recovery", [&] { e.recovery->offer(); });
    e.recovery.reset();
    require(problems.isEmpty(), problems.join("\n"));
    std::cout << "UX checks passed · " << captures.size() << " views, " << dialogs
              << " dialogs, compact layout, tools and placement\n";
}

// Keep dispatch and GPU readback separate. Neither measurement is display latency.
void placementTimings(Editor &e) {
    auto v = e.v;
    const auto count = e.w.count;
    const int y = e.w.bounds().hi.y + 1;
    v->layer(y, false);
    v->setPlane(1, true);
    v->target = V3(0, y, .5f);
    v->distance = 42;
    e.use(block("oak_fence"));
    QCoreApplication::processEvents();
    auto frame = [&] { require(!v->grabFramebuffer().isNull(), "read back a frame"); };
    frame();
    v->makeCurrent();
    std::cout << "Placement · " << count << " blocks · " << v->width() << " x " << v->height() << " · "
              << v->context()->functions()->glGetString(GL_RENDERER) << "\n";
    v->doneCurrent();
    auto stats = [](const char *name, std::vector<double> samples) {
        std::ranges::sort(samples);
        std::cout << name << " (" << samples.size() << ") · median " << samples[samples.size() / 2]
                  << " ms · p95 " << samples[(samples.size() * 95 - 1) / 100] << " ms\n";
    };
    std::vector<double> click, swipe, frames;
    for (bool drag : {false, true}) {
        for (bool remove : {false, true}) {
            auto button = remove ? Qt::LeftButton : Qt::RightButton;
            QElapsedTimer timer;
            for (int i = 0; i < 32; ++i) {
                QPoint pos(qRound((v->width() - 1) * .5 + (i - 15.5) * v->height() / (.68866 * 42)),
                           v->rect().center().y());
                auto send = [&](QEvent::Type type) {
                    QMouseEvent m(
                        type, pos, v->mapToGlobal(pos), type == QEvent::MouseMove ? Qt::NoButton : button,
                        type == QEvent::MouseButtonRelease ? Qt::NoButton : button, Qt::ControlModifier);
                    QApplication::sendEvent(v, &m);
                };
                timer.start();
                if (!drag || i == 0)
                    send(QEvent::MouseButtonPress);
                else
                    send(QEvent::MouseMove);
                if (!drag || i == 31)
                    send(QEvent::MouseButtonRelease);
                (drag ? swipe : click).push_back(timer.nsecsElapsed() / 1e6);
                require(e.w.count == count + (remove ? 31 - i : i + 1), "one fence post per target");
                timer.start();
                frame();
                frames.push_back(timer.nsecsElapsed() / 1e6);
            }
        }
    }
    stats("Press and release", click);
    stats("Stroke step", swipe);
    stats("Frame and synchronous readback", frames);

    // Include a real surface hit, a partial model, orientation, paired
    // mouse events and the first visible frame. Exercise both cameras.
    e.w.begin("Placement test wall");
    for (int x = -16; x < 16; ++x)
        e.w.put({x, y + 2, 0}, block("stone_bricks"));
    e.w.commit();
    v->layer(0, false);
    v->setPlane(2, true);
    v->target = V3(0, y + 2.75f, 1);
    e.use(block("oak_stairs"));
    QElapsedTimer timer;
    for (bool play : {false, true}) {
        if (play) {
            e.play.enter();
            e.play.player.flying = true;
            v->angle(0, 0);
            QCoreApplication::processEvents();
        }
        std::vector<double> events, complete;
        for (int x = -16; x < 16; ++x) {
            auto pos = v->rect().center();
            if (play) {
                e.play.player.feet = V3(x + .5f, y + 2.75f - 1.62f, 4.5f);
                e.play.aim();
            } else {
                pos.setX(qRound((v->width() - 1) * .5 + (x + .5) * v->height() / (.68866 * v->distance)));
                v->locate(pos);
            }
            Pos cell(x, y + 2, 1);
            auto expected = play ? e.play.placement.id : v->brushId;
            require(stateDefaults(expected).value("half") == "top", "high face points at a top stair");
            for (bool remove : {false, true}) {
                auto button = remove ? Qt::LeftButton : Qt::RightButton;
                timer.start();
                for (auto type : {QEvent::MouseButtonPress, QEvent::MouseButtonRelease}) {
                    QMouseEvent m(type, pos, v->mapToGlobal(pos), button,
                                  type == QEvent::MouseButtonPress ? button : Qt::NoButton, Qt::NoModifier);
                    QApplication::sendEvent(v, &m);
                }
                events.push_back(timer.nsecsElapsed() / 1e6);
                frame();
                complete.push_back(timer.nsecsElapsed() / 1e6);
                require(e.w.get(cell) == (remove ? 0 : expected) && !e.w.active, "aimed stair and removal");
                if (play)
                    e.play.advance(.1f);
            }
        }
        stats(play ? "Play face input" : "Editor face input", events);
        stats(play ? "Play face input through readback" : "Editor face input through readback", complete);
        if (play)
            e.play.leave();
    }

    // At the maximum brush size the first stamp touches 117,649 cells,
    // but every additional one-cell step should visit just the new layer.
    e.load({});
    e.use(block("stone"));
    v->radius = 24;
    v->roundBrush = false;
    v->setPlane(1, true);
    v->target = V3(.5f, 0, .5f);
    v->distance = 100;
    const auto center = v->rect().center();
    v->locate(center);
    std::vector<double> largeHover, largeSteps, largeFrames;
    for (int i = 0; i < 16; ++i) {
        timer.start();
        v->locate(center + QPoint(8 * i, 0));
        frame();
        largeHover.push_back(timer.nsecsElapsed() / 1e6);
    }
    stats("49-block cube hover and readback", largeHover);
    require(v->ghost.total == 6 * 49 * 49, "one top face per brush column");
    v->roundBrush = true;
    Set columns;
    shape({Pos(-24), Pos(24)}, Tool::Sphere, false, [&](Pos q) { columns.insert({q.x, 0, q.z}); });
    v->locate(center);
    frame();
    require(v->ghost.total == 6 * int(columns.size()), "sphere preview matches the surface of the stamp");
    v->roundBrush = false;
    v->setPlane(2, true);
    v->target = V3(.5f, .5f, 0);
    v->layer(0, true);
    v->locate(center);
    frame();
    require(v->ghost.total == 6 * 49 * 25, "front preview ends at the clip layer");
    v->layer(0, false);
    v->target = V3(.5f, 0, .5f);
    v->setPlane(1, true);
    timer.start();
    QTest::mousePress(v, Qt::RightButton, {}, center);
    std::cout << "First cube stamp · " << timer.nsecsElapsed() / 1e6 << " ms\n";
    require(e.w.count == 49 * 49 * 49, "first cube");
    frame();
    auto pos = center;
    for (int i = 1; i <= 32; ++i) {
        pos = center + QPoint(qRound(i * v->height() / (.68866 * v->distance)), 0);
        timer.start();
        v->moveTool(pos, {});
        largeSteps.push_back(timer.nsecsElapsed() / 1e6);
        require(e.w.count == 49 * 49 * (49 + i), "one slice per step");
        timer.start();
        frame();
        largeFrames.push_back(timer.nsecsElapsed() / 1e6);
    }
    stats("49-block cube step", largeSteps);
    stats("49-block cube frame and readback", largeFrames);
    timer.start();
    QTest::mouseRelease(v, Qt::RightButton, {}, pos);
    std::cout << "Finish cube stroke · " << timer.nsecsElapsed() / 1e6 << " ms\n";
    require(!e.w.active && e.w.history.size() == 1, "one large stroke");
    e.undo();
    require(!e.w.count, "undo large stroke");
}

// Regression cases for interactions which are hard to catch with a still image.
// Drive native mouse and shortcut handlers, including a coalesced release.
void strokeChecks(Editor &e) {
    for (auto material : {"oak_log", "grass_block", "smooth_stone", "glass", "copper_block"}) {
        auto placed = PlacementAudio::impact(block(material), false, 1);
        auto broken = PlacementAudio::impact(block(material), true, 1);
        auto peak = [](auto &sample) {
            double amp = 0;
            for (float value : sample)
                amp = std::max(amp, std::abs(double(value)));
            return amp;
        };
        for (auto sample : {&placed, &broken})
            require(sample->front() == 0 && sample->back() == 0 && peak(*sample) > .02 && peak(*sample) < .45,
                    "bounded, click-free feedback");
    }
    if (PlacementAudio::supported()) {
        // Never send the automated checks to a physical device.
        qputenv("SDL_AUDIO_DRIVER", "dummy");
        PlacementAudio audio;
        require(audio.enable(true), "silent test audio device");
        audio.play(block("glass"), false);
        audio.play(block("grass_block"), true);
        audio.play(block("stone"), false);
        audio.play(block("stone"), true);
        audio.enable(false);
        require(audio.enable(true), "audio resumes after muting");
        audio.enable(false);
    }
    auto v = e.v;
    auto &w = e.w;
    auto selected = v->selected;
    auto bar = e.hotbar->items;
    auto stone = block("stone"), gold = block("gold_block");
    for (auto material : {"glass", "light_blue_stained_glass_pane"}) {
        const auto &model = e.assets.get(block(material));
        require(model.glass && !model.solid &&
                    std::ranges::any_of(
                        model.faces,
                        [&](const Face &f) {
                            const auto &image = e.assets.textures.at(f.texture);
                            return image.pixelColor(image.width() / 2, image.height() / 2).alpha() < 255;
                        }),
                "transparent glass in block and pane models");
    }
    const auto fence = block("oak_fence[east=true]");
    Aim ray;
    float reach = 5;
    if (!e.assets.get(fence).pickBoxes.empty()) {
        require(!aimAtBlock(e.assets, {.85f, .1f, 3}, {0, 0, -1}, {}, fence, reach, ray),
                "pick through the gap under a fence rail");
    }
    require(aimAtBlock(e.assets, {.5f, .1f, 3}, {0, 0, -1}, {}, fence, reach, ray) &&
                std::abs(ray.point.z - .625f) < .001f,
            "pick the actual fence post");
    if (!e.assets.jar) {
        const auto &slabFaces = e.assets.get(block("oak_slab")).faces;
        float highest = 0;
        for (auto &face : slabFaces)
            for (auto p : face.p)
                highest = std::max(highest, p.y);
        require(highest == .5f, "fallback slab model matches the picked half");
    }
    const bool previousFreeCam = v->freeCam;
    v->setFreeCam(true);
    e.load({});
    v->radius = 0;
    v->resize(801, 601);
    auto center = v->rect().center();
    auto place = [&](Qt::KeyboardModifiers mods = {}) {
        QTest::mouseClick(v, Qt::RightButton, mods, center);
    };
    auto remove = [&] { QTest::mouseClick(v, Qt::LeftButton, {}, center); };
    auto press = [&] { QTest::mousePress(v, Qt::RightButton, {}, center); };
    auto release = [&](QPoint end) { QTest::mouseRelease(v, Qt::RightButton, {}, end); };
    auto look = [&](V3 at, float pitch = 0) {
        v->target = at;
        v->distance = 10;
        v->angle(0, pitch);
        v->locate(center);
    };
    // At a straight-down heading the grid is exactly one camera distance away.
    // Both the picked point and its projected pixel must follow the chosen lens.
    {
        QScopedValueRollback restoreFov(v->fieldOfView);
        look({.5f, 0, .5f}, 1.57079633f);
        auto pixel = center + QPoint(173, 88);
        for (int fov : {45, 75}) {
            v->fieldOfView = fov;
            auto hit = v->trace(pixel, true);
            float span = 2 * v->distance * std::tan(glm::radians(fov * .5f));
            float x = v->target.x + (pixel.x() - center.x()) * span / v->height();
            require(hit.valid && std::abs(hit.point.x - x) < .001f, "Free cam field of view scales picking");
            auto clip = v->vp * glm::vec4(hit.point, 1);
            QPointF projected((1 + clip.x / clip.w) * v->width() * .5 - .5,
                              (1 - clip.y / clip.w) * v->height() * .5 - .5);
            require(QLineF(projected, pixel).length() < .01, "Free cam picking matches the rendered pixel");
        }
    }
    e.use(gold, false);
    look({.5f, 0, .5f}, .12f);
    QList<Id> sounds;
    QScopedValueRollback restoreImpact(v->playImpact);
    v->playImpact = [&](Id id, bool remove) { sounds << (remove ? 0 : id); };
    remove();
    require(sounds.empty(), "empty erasure stays quiet");
    press();
    require(sounds == QList<Id>{gold}, "contact feedback on press");
    auto last = center + QPoint(207, 0);
    require(v->trace(center).p == Pos(0), "contact depth stable at a grazing angle");
    auto end = v->trace(last);
    QTest::qWait(80);
    release(last);
    require(sounds == QList<Id>{gold, gold}, "one sound for a coalesced step, no extra on release");
    require(end.p.x >= 2 && w.count == end.p.x + 1 && w.history.size() == 1, "fast horizontal swipe");
    for (int x = 0; x <= end.p.x; ++x)
        require(w.get({x, 0, 0}) == gold, "no gaps or depth drift");
    w.undo();
    press();
    QTest::mouseMove(v, last);
    QTest::keyClick(v, Qt::Key_Escape);
    release(last);
    require(!v->dragging && !w.active && !w.count && w.history.empty() && w.future.size() == 1,
            "escape discards drag and preserves redo");

    press();
    remove();
    require(v->dragging && !v->erasing && w.active && w.get({}) == gold,
            "releasing the other button leaves placement active");
    v->moveTool(last, {});
    release(center);
    require(v->skipped.isEmpty() && w.count == end.p.x + 1, "backtracking does not report an obstacle");
    w.undo();
    press();
    QEvent leave(QEvent::Leave);
    QApplication::sendEvent(v, &leave);
    release(last);
    require(w.count == 2 && w.get({}) && w.get(end.p), "no connecting line across a viewport exit");
    w.undo();

    w.put({}, stone);
    look({.5f, .5f, 1});
    require(v->focus == Pos(0, 0, 1) && v->hit.found, "face target");
    QTest::keyPress(v, Qt::Key_Shift);
    require(v->fly.isActive() && !v->erasing && v->focus == Pos(0, 0, 1),
            "descending keeps the placement preview on the face");
    place(Qt::ShiftModifier);
    QTest::keyRelease(v, Qt::Key_Shift);
    require(w.get({0, 0, 1}) == gold && w.get({}) == stone, "place during descent");
    remove();
    require(!v->erasing && v->tool == Tool::Build && v->focus.z == 1 && w.count == 1 && w.get({}) == stone,
            "left click breaks the targeted block and restores the placement preview");
    look({.5f, .5f, 1});
    e.chooseTool(Tool::Paint);
    require(v->focus == Pos{}, "tool change retraces a stationary cursor");
    QTest::mouseClick(v, Qt::LeftButton, Qt::AltModifier, center);
    QTest::keyRelease(v, Qt::Key_Alt);
    require(v->tool == Tool::Paint && v->selected == stone && w.count == 1, "temporary sampler");
    e.chooseTool(Tool::Build);
    e.use(block("oak_log"), false);
    require(stateDefaults(v->brushId).value("axis") == "z", "side log orientation");
    auto shown = v->brushId;
    QTest::keyClick(v, Qt::Key_R);
    require(stateDefaults(v->brushId).value("axis") == "x" && v->brushId == v->selected,
            "rotate the displayed side log, then hold its orientation");
    e.use(block("oak_log"), false);
    require(v->brushId == shown, "choosing a fresh log restores automatic placement");
    place();
    require(w.get({0, 0, 1}) == shown && w.count == 2, "commit matches oriented preview");
    QTest::keyClick(v, Qt::Key_Z, Qt::ControlModifier);
    require(v->focus.z == 1 && w.count == 1, "undo retargets the cursor");
    e.use(block("oak_log[axis=y]"), false);
    place();
    require(w.get({0, 0, 1}) == v->selected, "explicit state wins");
    w.undo();

    auto slab = block("oak_slab");
    e.use(slab, false);
    w.put({0, 0, 1}, slab);
    look({.5f, .75f, 1});
    require(v->hit.p == Pos{} && !v->placementIssue.isEmpty(), "pass above slab but do not replace it");
    place();
    require(w.get({0, 0, 1}) == slab, "occupied inset cell protected");
    remove();
    require(!w.get({}) && w.get({0, 0, 1}) == slab, "blocked placement still allows breaking behind a slab");
    v->setPlane(2);
    v->setDepth(1);
    require(v->over && !v->hit.found && v->hit.p == Pos(0, 0, 1), "ray clears slab above the workplane cell");
    remove();
    require(w.get({0, 0, 1}) == slab && !w.active, "a miss leaves the slab in the grid cell intact");
    QTest::mouseClick(v, Qt::LeftButton, Qt::ControlModifier, center);
    QTest::keyRelease(v, Qt::Key_Control);
    require(!w.count, "explicit grid break removes the slab");
    e.undo();
    v->setPlane(1);
    e.undo();
    look({.5f, .5f, 1.5f}, 1.57079633f);
    require(v->hit.point.y == .5f && v->focus == Pos(0, 0, 1), "slab surface at half height");
    place();
    require(stateDefaults(w.get({0, 0, 1})).value("type") == "double" && w.count == 2, "double slab");
    e.use(gold, false);
    v->layer(0, true);
    require(!v->placementIssue.isEmpty(), "clip warning before click");
    place();
    require(w.get({0, 0, 1}) != gold, "clip cannot turn build into silent paint");
    QTest::keyPress(v, Qt::Key_Control);
    require(v->throughPlane && !v->hit.found && v->placementIssue.isEmpty(),
            "control shows plane through model");
    QTest::keyRelease(v, Qt::Key_Control);
    place(Qt::ControlModifier);
    QTest::keyRelease(v, Qt::Key_Control);
    require(w.get({0, 0, 1}) == gold, "explicit grid placement");
    e.load({});
    e.use(block("oak_door"), false);
    w.put({0, 1, 0}, stone);
    look({.5f, 0, .5f}, 1.57079633f);
    v->aimTool(center, Qt::ControlModifier);
    require(!v->placementIssue.isEmpty(), "second half collision predicted");
    place(Qt::ControlModifier);
    QTest::keyRelease(v, Qt::Key_Control);
    require(!w.get({}) && !w.active && !w.revision, "blocked pair leaves no undo transaction");

    e.load({});
    e.use(block("red_bed"), false);
    w.put({}, stone);
    w.put({1, 1, 0}, stone);
    v->target = {.5f, 1, .5f};
    v->angle(-1.57079633f, .98f);
    v->locate(center);
    require(v->focus == Pos(0, 1, 0) && !v->placementIssue.isEmpty(), "obstructed bed cannot turn away");
    place();
    require(w.count == 2 && !w.active, "blocked bed leaves the design untouched");
    w.put({1, 1, 0}, 0);
    v->locate(center);
    auto bed = v->brushPreview;
    require(bed.size() == 2 && bed.contains({1, 1, 0}), "projected bed follows camera heading");
    place();
    for (auto [cell, id] : bed)
        require(w.get(cell) == id, "bed matches both preview cells");
    remove();
    require(w.count == 1 && w.get({}) == stone, "erase whole bed");

    e.load({});
    e.use(gold, false);
    // A close wall lies well in front of the orbit pivot. Zoom must approach
    // the same off-center texel, including with pixel-only trackpad events.
    v->setFreeCam(false);
    w.put({0, 0, 6}, stone);
    look({.5f, .5f, 0});
    auto pointer = center + QPoint(76, 35);
    auto wall = v->trace(pointer);
    require(wall.found && wall.point.z == 7, "point on wall");
    for (int i = 0; i < 30; ++i) {
        QWheelEvent wheel(pointer, v->mapToGlobal(pointer), i % 2 ? QPoint(0, 80) : QPoint(),
                          i % 2 ? QPoint() : QPoint(0, 120), {}, {}, Qt::NoScrollPhase, false);
        QApplication::sendEvent(v, &wheel);
        auto current = v->trace(pointer);
        require(current.found && glm::distance(current.point, wall.point) < .0005f && v->eye.z > 7.4f,
                "stable perspective zoom at wall");
        if (i == 1)
            require(v->distance < 2.2f, "trackpad zoom");
    }

    e.load({});
    w.put({1, 0, 0}, stone);
    look({.5f, 0, .5f}, 1.57079633f);
    press();
    v->moveTool(center + QPoint(87, 0), {});
    v->moveTool(center + QPoint(88, 0), {});
    require(!v->placementIssue.isEmpty(), "blocked stamp stays marked until the next cell");
    release(last);
    require(w.get({1, 0, 0}) == stone && w.get({2, 0, 0}) == gold && w.history.size() == 1,
            "ordinary stroke skips occupied cells and continues beyond");
    QTest::mousePress(v, Qt::LeftButton, {}, center);
    QTest::mouseRelease(v, Qt::LeftButton, {}, last);
    require(!w.count && w.history.size() == 2, "left drag breaks a mixed row in one stroke");
    w.undo();
    require(w.get({}) == gold && w.get({1, 0, 0}) == stone && w.get({2, 0, 0}) == gold,
            "undo restores the full row");
    w.undo();
    v->mirrorX = true;
    v->mirrorTwice.x = 1;
    v->locate(center);
    require(!v->placementIssue.isEmpty(), "occupied mirror target is reported before placement");
    sounds.clear();
    place();
    require(sounds.empty(), "a blocked click stays quiet");
    require(w.count == 1 && w.get({1, 0, 0}) == stone, "a rejected mirror leaves no partial stamp");
    v->mirrorX = false;
    press();
    QTest::keyClick(v, Qt::Key_Z, Qt::ControlModifier);
    release(center);
    require(!w.active && w.count == 1 && !w.history.size(), "undo during stroke cancels just the stroke");

    // The contact height and heading belong to the stroke. Local corner
    // shapes and hinges belong to the individual cells along it.
    e.load({});
    for (int x = 0; x < 3; ++x)
        w.put({x, 0, 0}, stone);
    auto east = block("spruce_stairs[facing=east]"), west = block("spruce_stairs[facing=west]");
    w.put({0, 1, -1}, east);
    w.put({2, 1, -1}, west);
    e.use(block("oak_stairs"), false);
    look({.5f, 1, .5f}, 1.1f);
    auto row = [&](int x, QString key) { return stateDefaults(w.get({x, 1, 0})).value(key); };
    auto draw = [&](int length) {
        press();
        release(center + QPoint(87 * (length - 1), 0));
    };
    draw(3);
    require(row(0, "shape") == "outer_right" && row(1, "shape") == "straight" &&
                row(2, "shape") == "outer_left" && w.get({0, 1, -1}) == east && w.get({2, 1, -1}) == west,
            "a fast stair stroke adapts at both corners without changing the existing roof");
    w.undo();
    e.use(block("oak_stairs[shape=inner_left]"), false);
    draw(3);
    require(row(0, "shape") == "inner_left" && row(2, "shape") == "inner_left",
            "explicit stair shapes remain pinned across a stroke");
    w.undo();
    e.use(block("oak_door"), false);
    look({.25f, 1, .5f}, 1.1f);
    draw(2);
    require(row(0, "hinge") == "left" && row(1, "hinge") == "right" && w.count == 9,
            "double doors hinge on the outside of a dragged pair");
    w.undo();
    e.use(block("oak_slab"), false);
    w.put({0, 1, 0}, block("oak_slab"));
    w.put({1, 1, 0}, block("oak_slab[type=bottom]"));
    look({.5f, 1.5f, .5f}, 1.1f);
    draw(3);
    require(row(0, "type") == "double" && row(1, "type") == "double" && !w.get({2, 1, 0}),
            "merge equivalent slab states without filling an empty cell");
    w.undo();
    e.load({});
    w.put({0, 1, 0}, stone);
    w.put({0, 0, 1}, stone);
    w.put({1, 2, 1}, stone);
    e.use(block("lantern"), false);
    look({.5f, 1.4f, 1});
    draw(2);
    require(stateDefaults(w.get({0, 1, 1})).value("hanging") == "false" &&
                stateDefaults(w.get({1, 1, 1})).value("hanging") == "true" && w.history.size() == 1,
            "lanterns follow the support above or below each step of the stroke");
    w.undo();
    e.use(gold, false);

    // The incremental brush must cover exactly the same volume as the union
    // of full stamps, including diagonals, reverse motion and negative cells.
    for (bool round : {false, true}) {
        e.load({});
        v->radius = 4;
        v->roundBrush = round;
        look({.5f, 0, .5f}, 1.57079633f);
        press();
        Set expected;
        Pos prev = v->start;
        for (auto delta : {QPoint(227, 140), QPoint(-293, -112), QPoint(0, -271)}) {
            v->moveTool(center + delta, {});
            line(prev, v->focus, [&](Pos q) {
                shape({q - 4, q + 4}, round ? Tool::Sphere : Tool::Box, false,
                      [&](Pos p) { expected.insert(p); });
            });
            prev = v->focus;
        }
        release(v->cursorPos);
        require(w.history.size() == 1 && size_t(w.count) == expected.size() &&
                    std::ranges::all_of(expected, [&](Pos p) { return w.get(p) == gold; }),
                "incremental brush matches complete stamps");
        w.undo();
        require(w.count == 0, "bulk stroke is one undo");
    }
    v->radius = 0;
    v->roundBrush = false;
    e.hotbar->items = bar;
    e.use(selected, false);
    v->setFreeCam(previousFreeCam);
    e.load({});
}
