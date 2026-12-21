#include "play.h"
#include "buildinventory.h"
#include "placement.h"
#include "editor.h"
#include "details.h"

namespace {
constexpr float reach = 5.5f;
constexpr V3 eyeHeight(0, 1.62f, 0);
constexpr Pos up(0, 1, 0);

bool interactive(Id id) {
    auto path = base(nameOf(id));
    return (path.endsWith("_door") || path.endsWith("_trapdoor") || path.endsWith("_fence_gate")) &&
           stateOptions(id).contains("open");
}
} // namespace

PlayMode::PlayMode(Editor &e) : editor(e), visible([this](Pos p) { return view->visibleBlock(p); }) {
    tick.setTimerType(Qt::PreciseTimer);
    QObject::connect(&tick, &QTimer::timeout, &editor,
                     [this] { advance(std::min(clock.restart(), 100LL) * .001f); });
    recenter.setSingleShot(true);
    QObject::connect(&recenter, &QTimer::timeout, &editor, [this] { centerMouse(); });
}

void PlayMode::enter() {
    if (active())
        return;
    auto v = editor.v;
    v->finishStroke();
    if (v->w.active)
        return;
    if (v->movingDetail >= 0)
        v->cancel();
    v->stopNavigation();
    v->space = false;
    previous = {v->target, v->yaw, v->pitch, v->distance, v->ortho, v->freeCam, v->cut};
    previousCursor = QCursor::pos();
    // Keep a close Free cam viewpoint. From an overview, start within
    // reach of the indicated face even when Free cam is the default.
    auto hit = v->trace(v->over ? v->cursorPos : v->rect().center());
    auto bounds = v->visibleBounds();
    floor = bounds.valid() ? std::min(v->planeOrigin.y, bounds.lo.y) : v->planeOrigin.y;
    spawnYaw = v->yaw;
    spawnPitch = v->pitch;
    spawnEye = v->eye;
    startWalking = false;
    if (!v->freeCam || (hit.valid && glm::distance(spawnEye, hit.point) > reach)) {
        spawnPitch = hit.found ? std::clamp(v->pitch, -.65f, .85f) : .48f;
        V3 point = hit.found ? V3(hit.p) + .5f + V3(hit.n) * .5f
                             : V3(hit.valid ? hit.p : Pos(glm::floor(v->target))) + .5f;
        if (!hit.found)
            point.y = floor;
        if (hit.found && hit.n.y)
            spawnPitch = hit.n.y * .83f;
        V3 ahead(-sin(spawnYaw), 0, -cos(spawnYaw));
        float distance = hit.found ? 4.3f : 1.62f / sin(spawnPitch);
        spawnEye = point - distance * (ahead * cosf(spawnPitch) - V3(up) * sinf(spawnPitch));

        // From a wide overview with no specific target, approach the build at
        // human height from the near side. Leave sparse or tall sites alone.
        auto size = bounds.size();
        if (!v->over && !v->w.selection && !v->ortho && !v->cut && (v->freeCam || v->distance > 32) &&
            std::min(size.x, size.z) >= 16 && size.y < 256) {
            float yaw = std::round(v->yaw / 1.57079633f) * 1.57079633f;
            auto side = Pos(glm::round(V3(sin(yaw), 0, cos(yaw))));
            auto approach = bounds.lo + size / 2 + side * (size * 2 / 5);
            // Look for a path or a dry landing in a narrow strip at the front.
            int best = 0;
            for (int i = 0; i <= 16 && best < 2; ++i) {
                Pos p = approach + Pos(side.z, 0, -side.x) * (i % 2 ? -(i + 1) / 2 : i / 2);
                for (p.y = bounds.hi.y; p.y >= bounds.lo.y; --p.y) {
                    Id id = v->visibleBlock(p);
                    if (!id)
                        continue;
                    auto material = base(nameOf(id));
                    if (material == "minecraft:water" || material == "minecraft:lava")
                        break;
                    if (playerCollision(id).empty())
                        continue;
                    int score = material == "minecraft:dirt_path" ? 2 : 1;
                    if (score > best) {
                        best = score;
                        spawnEye = V3(p) + V3(.5f, 1.f, .5f) + eyeHeight;
                        spawnYaw = yaw;
                        spawnPitch = -.15f;
                        startWalking = true;
                    }
                    break;
                }
            }
        }
    }

    view = v;
    v->play = this;
    v->freeCam = v->ortho = v->over = false;
    v->distance = 4;
    if (v->cut) {
        v->cut = false;
        v->rebuild = true;
    }
    auto hide = [&](QWidget *widget) {
        if (widget != view && !widget->isHidden()) {
            hidden << widget;
            widget->hide();
        }
    };
    for (auto widget : editor.centralWidget()->findChildren<QWidget *>(Qt::FindDirectChildrenOnly))
        hide(widget);
    for (auto dock : editor.findChildren<QDockWidget *>())
        hide(dock);
    hide(editor.floatBox);
    editor.hotbar->setAttribute(Qt::WA_TransparentForMouseEvents);
    editor.toast->hide();
    editor.centralWidget()->layout()->activate();
    editor.arrange();
    canWarp = !QGuiApplication::platformName().startsWith("wayland");
    spawn();
    resume();
}

void PlayMode::spawn() {
    placed.clear();
    restingHit.reset();
    chips.clear();
    swing = denied = stride = sway = 0;
    view->yaw = spawnYaw;
    view->pitch = spawnPitch;
    player = {};
    player.flying = !startWalking;
    floor = std::min(floor, view->visibleBounds().lo.y);
    player.floorY = floor;
    player.feet = spawnEye - eyeHeight;
    recover();
    aim();
}

void PlayMode::recover() {
    if (!player.recover(visible)) {
        player.feet.y = view->visibleBounds().hi.y + 2.f;
        player.velocity = {};
        player.flying = true;
    }
}

void PlayMode::leave() {
    if (!active())
        return;
    view->ignoreRepeats.unite(held);
    pause();
    auto v = view;
    v->play = nullptr;
    view = nullptr;
    v->target = previous.target;
    v->yaw = previous.yaw;
    v->pitch = previous.pitch;
    v->distance = previous.distance;
    v->ortho = previous.ortho;
    v->freeCam = previous.freeCam;
    v->rebuild |= previous.cut != v->cut;
    v->cut = previous.cut;
    editor.hotbar->setAttribute(Qt::WA_TransparentForMouseEvents, false);
    for (auto &widget : hidden)
        if (widget)
            widget->show();
    hidden.clear();
    editor.centralWidget()->layout()->activate();
    editor.arrange();
    v->setFocus();
    v->stopNavigation();
    // Checks run in an unseen window. The desktop's own pointer must not aim there.
    if (!editor.testing) {
        if (canWarp)
            QCursor::setPos(previousCursor);
        v->cursorPos = v->mapFromGlobal(previousCursor);
    }
    v->camera();
    v->refreshHover();
    v->planeChanged();
    editor.updateUi(true);
}

void PlayMode::pause() {
    paused = true;
    restingHit.reset();
    tick.stop();
    recenter.stop();
    held.clear();
    lastJump.invalidate();
    jumpQueued = false;
    scroll = 0;
    repeat = Qt::NoButton;
    swing = denied = stride = sway = 0;
    chips.clear();
    placed.clear();
    player.velocity = {};
    if (QWidget::mouseGrabber() == view)
        view->releaseMouse();
    view->setCursor(Qt::ArrowCursor);
    view->update();
}

void PlayMode::centerMouse() {
    recenter.stop();
    if (!canWarp) {
        lastMouse = view->mapFromGlobal(QCursor::pos());
        return;
    }
    // Keep the hidden pointer away from screen edges, including when part
    // of the window is off screen. Normal movement needs no cursor warp.
    auto area = view->rect();
    if (!editor.testing && view->screen()) {
        auto screen = view->screen()->geometry().translated(-view->mapToGlobal(QPoint()));
        if (area.intersects(screen))
            area &= screen;
    }
    int x = area.width() / 5, y = area.height() / 5;
    mouseRange = area.adjusted(x, y, -x, -y);
    lastMouse = mouseRange.center();
    if (!editor.testing)
        QCursor::setPos(view->mapToGlobal(mouseRange.center()));
}

void PlayMode::moveMouse(QPointF point) {
    auto delta = point - lastMouse;
    lastMouse = point;
    // Let queued motion finish in the same coordinate system. Recentering
    // inside each move can count the same travel several times in a burst.
    if (canWarp) {
        if (mouseRange.contains(point.toPoint()))
            recenter.stop();
        else if (!recenter.isActive())
            recenter.start(0);
    }
    if (!delta.isNull()) {
        view->turnMouse(delta);
        aim();
    }
}

void PlayMode::resume() {
    if (!active())
        return;
    paused = false;
    aim();
    view->setFocus();
    view->setCursor(Qt::BlankCursor);
    if (!editor.testing)
        view->grabMouse();
    centerMouse();
    clock.start();
    tick.start(16);
    view->update();
}

void PlayMode::advance(float seconds) {
    if (!active() || paused)
        return;
    auto down = [&](int key) { return int(held.contains(key)); };
    int x = down(Qt::Key_Right) - down(Qt::Key_Left);
    int y = down(Qt::Key_Down) - down(Qt::Key_Up);
    if (x || y)
        view->turn(-x * seconds * 1.8f, y * seconds * 1.8f, false);
    auto right = view->right;
    auto wish = right * float(down(Qt::Key_D) - down(Qt::Key_A)) +
                V3(right.z, 0, -right.x) * float(down(Qt::Key_W) - down(Qt::Key_S));
    auto eye = player.eye();
    player.step(seconds, wish, jumpQueued || down(Qt::Key_Space), down(Qt::Key_Shift), down(Qt::Key_Control),
                visible);
    jumpQueued = false;
    if (!player.floorY && !player.flying && player.feet.y < floor - 20) {
        player.velocity = {};
        player.flying = true;
        editor.notify("Flight enabled   ·   Home to return");
    }
    auto delta = player.eye() - eye;
    float travel = glm::length(V2(delta.x, delta.z));
    bool walking = !view->reduceMotion && !player.flying && player.grounded && travel > .0001f;
    if (walking)
        stride = std::fmod(stride + 4.1f * travel, 6.2831853f);
    if (!chips.empty()) {
        advanceChips(seconds);
        view->update();
    }
    if (swing > 0 || denied > 0 || walking || sway > 0) {
        sway += (float(walking) - sway) * std::min(1.f, seconds * 18.f);
        if (sway < .01f)
            sway = 0;
        swing = std::max(0.f, swing - seconds * 5.8f);
        if (swing == 0)
            placed.clear();
        denied = std::max(0.f, denied - seconds * 5.f);
        view->update();
    }
    if (x || y || eye != player.eye())
        aim();
    if (repeat && (delay -= seconds) <= 0) {
        // Carry the frame remainder, but never queue a burst after a stall.
        delay = std::max(.08f, delay + .18f);
        act(repeat, false);
    }
}

void PlayMode::key(QKeyEvent &event) {
    const auto code = event.key();
    if (event.isAutoRepeat())
        return;
    if (event.type() == QEvent::KeyRelease) {
        held.remove(code);
        if (code == Qt::Key_Shift)
            plan();
        return;
    }
    if (code == Qt::Key_F6) {
        leave();
        return;
    }
    if (paused) {
        if (code == Qt::Key_Escape || code == Qt::Key_Return || code == Qt::Key_Enter)
            resume();
        return;
    }
    if (code == Qt::Key_Escape) {
        pause();
        return;
    }
    bool ctrl = event.modifiers().testFlag(Qt::ControlModifier);
    if (ctrl && (code == Qt::Key_Z || code == Qt::Key_Y)) {
        repeat = Qt::NoButton;
        bool redo = code == Qt::Key_Y || event.modifiers().testFlag(Qt::ShiftModifier);
        auto &stack = redo ? editor.w.future : editor.w.history;
        if (!stack.empty()) {
            placed.clear();
            restingHit.reset();
            chips.clear();
            swing = denied = 0;
            auto name = stack.back().name;
            editor.w.undo(redo);
            editor.updateUi();
            recover();
            aim();
            editor.notify((redo ? "Redid   ·   " : "Undid   ·   ") + name);
        }
    } else if (ctrl && code == Qt::Key_S && !held.contains(Qt::Key_W) && !held.contains(Qt::Key_A) &&
               !held.contains(Qt::Key_D)) {
        pause();
        editor.save(event.modifiers().testFlag(Qt::ShiftModifier));
        resume();
    } else if (code == Qt::Key_M && !ctrl) {
        editor.soundAction->trigger();
    } else if (code == Qt::Key_E || code == Qt::Key_Slash) {
        pause();
        showBuildInventory(editor);
        resume();
    } else if (code == Qt::Key_F1 || code == Qt::Key_F7) {
        pause();
        if (code == Qt::Key_F7)
            editor.sensitivityAction->trigger();
        else
            editor.showGuide();
        resume();
    } else if (code >= Qt::Key_1 && code <= Qt::Key_9) {
        editor.slot = code - Qt::Key_1;
        editor.use(editor.hotbar->items[editor.slot]);
    } else if (code == Qt::Key_Home) {
        repeat = Qt::NoButton;
        spawn();
    } else if (code == Qt::Key_G) {
        if (player.floorY)
            player.floorY.reset();
        else {
            floor = std::min(floor, view->visibleBounds().lo.y);
            player.floorY = floor;
            recover();
        }
        editor.notify(player.floorY ? QString("Floor at Y %1").arg(floor) : "Floor hidden");
        aim();
    } else {
        held.insert(code);
        if (code == Qt::Key_Shift)
            plan();
        if (code == Qt::Key_F || (code == Qt::Key_Space && lastJump.isValid() && lastJump.elapsed() < 300)) {
            player.flying = !player.flying;
            player.velocity = {};
            jumpQueued = false;
            lastJump.invalidate();
            view->update();
        } else if (code == Qt::Key_Space) {
            // A quick tap can start and finish between two frames.
            jumpQueued = !player.flying;
            lastJump.start();
        }
    }
}

bool PlayMode::filter(QObject *object, QEvent *event) {
    auto type = event->type();
    // A site or detail review can enter a nested dialog loop during a click.
    if (!paused && ((type == QEvent::WindowDeactivate && object == &editor) ||
                    (type == QEvent::Show && qobject_cast<QDialog *>(object))))
        pause();
    if (object != view)
        return false;
    switch (type) {
    case QEvent::ShortcutOverride:
        // Keep editor shortcuts (including Ctrl+D while sprinting) out of play.
        if (static_cast<QKeyEvent *>(event)->key() == Qt::Key_F11)
            return false;
        event->accept();
        return true;
    case QEvent::KeyPress:
    case QEvent::KeyRelease:
        key(*static_cast<QKeyEvent *>(event));
        return true;
    case QEvent::FocusOut:
        pause();
        return true;
    case QEvent::Resize:
        if (!paused)
            centerMouse();
        return false;
    case QEvent::MouseMove:
        if (!paused)
            moveMouse(static_cast<QMouseEvent *>(event)->position());
        return true;
    case QEvent::MouseButtonPress:
    case QEvent::MouseButtonDblClick: {
        if (paused) {
            resume();
            return true;
        }
        auto button = static_cast<QMouseEvent *>(event)->button();
        repeat = button == Qt::LeftButton || button == Qt::RightButton ? button : Qt::NoButton;
        delay = .25f;
        act(button, true);
        return true;
    }
    case QEvent::MouseButtonRelease:
        if (static_cast<QMouseEvent *>(event)->button() == repeat) {
            repeat = Qt::NoButton;
            view->update();
        }
        return true;
    case QEvent::Wheel:
        if (!paused) {
            auto wheel = static_cast<QWheelEvent *>(event);
            scroll += wheel->angleDelta().y() ? wheel->angleDelta().y() : wheel->pixelDelta().y() * 2;
            if (std::abs(scroll) >= 120) {
                editor.slot = (editor.slot + 9 - (scroll / 120) % 9) % 9;
                scroll %= 120;
                editor.use(editor.hotbar->items[editor.slot]);
            }
        }
        return true;
    default:
        return false;
    }
}

// A short reach bounds the candidate volume regardless of project size. Intersect
// actual collision boxes so a ray can pass above a slab or through an open door.
void PlayMode::aim() {
    view->cameraAxes();
    auto origin = player.eye(), dir = view->forward;
    view->target = origin + dir * view->distance;
    view->camera();
    target = {};
    float closest = reach;
    if (player.floorY && dir.y < -.0001f) {
        float t = (*player.floorY - origin.y) / dir.y;
        if (t >= 0 && t <= closest) {
            V3 point = origin + dir * t;
            Pos cell = Pos(glm::floor(point));
            cell.y = *player.floorY - 1;
            if (legal(cell + up)) {
                target = {cell, up, point, {V3(cell), V3(cell) + 1.f}, 0, true};
                closest = t;
            }
        }
    }
    Box(glm::floor(origin), glm::floor(origin + dir * closest)).each([&](Pos p) {
        aimAtBlock(editor.assets, origin, dir, p, visible(p), closest, target);
    });
    plan();
}

void PlayMode::plan() {
    if (restingHit && (!target.valid || glm::distance(*restingHit, target.point) > .025f))
        restingHit.reset();
    placement = {};
    preview.clear();
    toggled.clear();
    usingBlock = target.valid && interactive(target.id) && !held.contains(Qt::Key_Shift);
    view->update();
    if (!target.valid)
        return;
    try {
        if (usingBlock)
            planToggle();
        else {
            placement = planPlacement(target.cell, target.normal, target.point, view->forward, view->selected,
                                      [&](Pos p) {
                                          if (player.floorY && p.y == *player.floorY - 1)
                                              return block("stone");
                                          return visible(p);
                                      });
            if (!placement.id)
                return;
            preview[placement.p] = placement.id;
            if (auto pair = partner(placement.id); pair.other)
                preview[placement.p + pair.offset] = pair.other;
            previewConnections(preview, visible);
        }
        for (auto [p, id] : usingBlock ? toggled : preview) {
            if (isProtected(view->survey.get(), p))
                placement.issue = "This cell is protected";
            else if (player.overlaps(p, id))
                placement.issue = "Step out of the way first";
        }
    } catch (const std::exception &ex) {
        placement.issue = ex.what();
    }
    if (!placement.issue.isEmpty()) {
        placement.id = 0;
        preview.clear();
        toggled.clear();
    }
}

void PlayMode::edit(Pos p, Id id) {
    // Limit this input to a single block without disturbing the editor's brush,
    // pending shape, selection, clipboard or symmetry settings.
    QScopedValueRollback tool(view->tool, Tool::Build);
    QScopedValueRollback radius(view->radius, 0);
    QScopedValueRollback mx(view->mirrorX, false), mz(view->mirrorZ, false);
    QScopedValueRollback pair(view->pairBlocks, true);
    auto before = visible(p);
    view->modify(p, id);
    if (isBuildStair(before) || isBuildStair(visible(p)))
        updateBuildStairs(editor.w, p, visible);
}

void PlayMode::planToggle() {
    auto toggle = [&](Pos p, Id id) {
        auto props = stateDefaults(id);
        props["open"] = props.value("open") == "true" ? "false" : "true";
        toggled[p] = block(state(nameOf(id), props));
    };
    if (auto pair = partner(target.id); pair.other) {
        Pos p = target.cell + pair.offset;
        if (resolvedState(visible(p)) != pair.other)
            fail("Repair the other half of this door first");
        toggle(p, visible(p));
    }
    toggle(target.cell, target.id);
}

void PlayMode::act(Qt::MouseButton button, bool initial) {
    if (editor.w.active)
        return;
    auto reject = [&](QString reason) {
        if (initial) {
            denied = 1;
            editor.notify(reason);
            view->update();
        }
    };
    if (!target.valid) {
        reject("Move closer or aim at a surface");
        return;
    }
    auto &w = editor.w;
    auto revision = w.revision;
    try {
        if (button == Qt::MiddleButton) {
            if (target.id) {
                int slot = editor.hotbar->items.indexOf(target.id);
                if (slot >= 0)
                    editor.slot = slot;
                editor.use(target.id);
            }
            return;
        }
        // Repeat placement never toggles a just-placed door.
        QScopedValueRollback connections(view->connectBlocks, true);
        if (button == Qt::LeftButton && target.id) {
            auto pair = partner(target.id);
            Pos other = target.cell + pair.offset;
            if (isProtected(view->survey.get(), target.cell) ||
                (pair.other && resolvedState(visible(other)) == pair.other &&
                 isProtected(view->survey.get(), other))) {
                reject("This cell is protected");
                return;
            }
            w.begin("Break " + pretty(target.id));
            edit(target.cell, 0);
        } else if (button == Qt::RightButton) {
            plan();
            if (usingBlock) {
                repeat = Qt::NoButton;
                if (!initial)
                    return;
                if (!placement.issue.isEmpty()) {
                    reject(placement.issue);
                    return;
                }
                w.begin("Toggle " + pretty(target.id));
                for (auto [p, next] : toggled) {
                    auto tile = compatibleTile(visible(p), next, w.tile(p));
                    w.put(p, next, tile ? &*tile : nullptr);
                }
            } else {
                if (!placement.id) {
                    reject(placement.issue);
                    return;
                }
                w.begin("Place " + pretty(placement.id));
                edit(placement.p, placement.id);
            }
        } else
            return;
        // Test the whole result, including a bed's head or new fence arms.
        auto probe = player;
        if (!probe.recover(visible) || probe.feet != player.feet) {
            w.cancel();
            reject("Step out of the way first");
            return;
        }
        view->finishEdit();
        editor.updateUi();
        const auto destination = placement.p;
        const bool building = revision != w.revision && button == Qt::RightButton && !usingBlock;
        restingHit.reset();
        if (revision == w.revision)
            repeat = Qt::NoButton;
        else {
            bool remove = button == Qt::LeftButton;
            if (view->playImpact)
                view->playImpact(remove || usingBlock ? target.id : placement.id, remove);
            confirmAction(remove);
        }
        recover();
        aim();
        // Inspect the new block without a second full-strength ghost
        // covering it. The next click remains live at the same point.
        if (building && target.valid && target.cell == destination)
            restingHit = target.point;
    } catch (const std::exception &ex) {
        w.cancel();
        repeat = Qt::NoButton;
        editor.notify(ex.what());
        aim();
    }
}

void PlayMode::paint(QPainter &p) const {
    const auto rect = view->rect();
    const auto center = rect.center();
    const QColor ink(17, 25, 34, 224), mint("#77edc7");
    p.setRenderHint(QPainter::Antialiasing);
    const QColor coral("#ff9a87"), blue("#92d1ff");
    bool blocked = !placement.issue.isEmpty();
    bool breaking = repeat == Qt::LeftButton && target.id;
    if (!paused && !placed.empty()) {
        p.save();
        p.setOpacity(swing * swing);
        for (auto [cell, id] : placed)
            view->outlineModel(p, cell, id, QColor("#caffee"), .13f);
        p.restore();
    }
    if (target.valid && !paused) {
        if (breaking)
            view->outlineModel(p, target.cell, target.id, coral, .12f);
        else if (showingPlacement()) {
            p.save();
            p.setOpacity(previewStrength());
            for (auto [cell, id] : preview)
                view->outlineModel(p, cell, id, QColor(152, 255, 223, 195), .06f);
            p.restore();
        }
        view->outlineFace(p, target.surface, target.normal,
                          blocked || breaking ? coral
                          : usingBlock        ? blue
                                              : mint);
    }
    if (!paused) {
        // A brief opening of the reticle confirms the edit on the same frame.
        int gap = 4 + qRound(3 * swing * swing);
        for (int pass = 0; pass < 2; ++pass) {
            p.setPen(QPen(pass ? denied > 0 ? coral : QColor(Qt::white) : ink, pass ? 2 : 4, Qt::SolidLine,
                          Qt::RoundCap));
            for (QPoint d : {QPoint(1, 0), QPoint(-1, 0), QPoint(0, 1), QPoint(0, -1)})
                p.drawLine(center + d * gap, center + d * (gap + 6));
            p.drawPoint(center);
        }
    }

    auto font = p.font();
    font.setPixelSize(13);
    font.setWeight(QFont::DemiBold);
    p.setFont(font);
    auto panel = [&](QRect r) {
        p.setPen(QPen(QColor(255, 255, 255, 48), 1));
        p.setBrush(ink);
        p.drawRoundedRect(r, 9, 9);
        p.setPen(Qt::white);
    };
    auto feet = Pos(glm::floor(player.feet));
    auto mode = player.flying ? "Flying" : player.crouching ? "Crouched" : "Walking";
    auto position =
        QString("%1     ·     X  %2    Y  %3    Z  %4").arg(mode).arg(feet.x).arg(feet.y).arg(feet.z);
    QRect status(20, 20, p.fontMetrics().horizontalAdvance(position) + 56, 38);
    panel(status);
    static const auto mark = logo();
    mark.paint(&p, status.left() + 13, status.top() + 10, 18, 18);
    p.drawText(status.adjusted(41, 0, 0, 0), Qt::AlignVCenter, position);
    auto tips = QString("WASD   Move      E   Blocks      F   Fly / walk      F1   Controls      Esc   Pause "
                        "     F6   Editor");
    if (rect.width() < 1250 || status.right() + p.fontMetrics().horizontalAdvance(tips) + 70 > rect.width())
        tips = "E   Blocks      F1   Controls      Esc   Pause      F6   Editor";
    if (paused)
        tips = "Esc   Resume      F6   Editor";
    QRect controls(0, 20, p.fontMetrics().horizontalAdvance(tips) + 32, 38);
    controls.moveRight(rect.right() - 20);
    panel(controls);
    p.drawText(controls, Qt::AlignCenter, tips);
    if (editor.toast->isHidden() && !paused) {
        QString action = usingBlock ? (stateDefaults(target.id).value("open") == "true" ? "Close" : "Open")
                         : placement.p == target.cell && placement.id ? "Merge"
                                                                      : "Place";
        if (placement.id && placement.p != target.cell && !target.id)
            action = "Place on grid";
        if (placement.id && placement.p != target.cell) {
            auto orientation = placementHint(placement.id);
            if (!orientation.isEmpty())
                action += "   ·   " + orientation;
        }
        QString hint = !target.valid ? "Aim at a surface within reach"
                       : breaking    ? "Breaking   " + pretty(target.id) + "     ·     Release to stop"
                       : blocked     ? placement.issue
                       : usingBlock  ? "Right   " + action + "      Shift + Right   Place"
                       : !target.id  ? "Right   " + action
                                     : "Left   Break      Right   " + action + "      Middle   Pick";
        auto material = pretty(view->selected);
        auto fm = p.fontMetrics();
        material = fm.elidedText(material, Qt::ElideRight, rect.width() / 3);
        auto width = fm.horizontalAdvance(material) + 46;
        hint = fm.elidedText(hint, Qt::ElideRight, rect.width() - width - 60);
        QRect caption(0, 0, width + fm.horizontalAdvance(hint) + 16, 34);
        caption.moveCenter(QPoint(center.x(), editor.hotbar->y() - 26));
        panel(caption);
        if (blocked || usingBlock || breaking)
            p.setPen(blocked || breaking ? coral : blue);
        p.drawText(caption.adjusted(width, 0, 0, 0), Qt::AlignVCenter, hint);
        p.setPen(QColor("#687984"));
        p.drawLine(caption.left() + width - 15, caption.top() + 9, caption.left() + width - 15,
                   caption.bottom() - 9);
        p.setPen(mint);
        p.drawText(caption.adjusted(16, 0, 0, 0), Qt::AlignVCenter, material);
    }
    if (paused) {
        p.fillRect(rect, QColor(7, 11, 17, 90));
        const QString text = "Esc, Enter or click to resume     ·     F6 to return to editor";
        QRect hint(0, 0, p.fontMetrics().horizontalAdvance(text) + 32, 50);
        hint.moveCenter(center);
        panel(hint);
        p.drawText(hint, Qt::AlignCenter, text);
    }
}
