#include "details.h"
#include "buildplacement.h"
#include "placement.h"
#include "view.h"
namespace {
const QColor mint("#66e9c2");
const QSet<int> flyKeys = {Qt::Key_W, Qt::Key_A, Qt::Key_S, Qt::Key_D};
const QSet<int> arrowKeys = {Qt::Key_Left, Qt::Key_Right,  Qt::Key_Up,
                             Qt::Key_Down, Qt::Key_PageUp, Qt::Key_PageDown};
bool twoPoints(Tool t) {
    return t == Tool::Select || (t >= Tool::Line && t <= Tool::Sphere);
}
QPointF center(const View *v) {
    return {v->width() - 64., 70};
}
QPointF tip(const View *v, V3 axis) {
    return center(v) + QPointF(glm::dot(v->right, axis), -glm::dot(v->up, axis)) * 36.;
}
QCursor precisionCursor(qreal scale) {
    // Keep an open center around the exact texel and a contrasting edge
    // against both dark masonry and sunlit snow. The window system tracks it.
    int side = qRound(25 * scale);
    QPixmap pixmap(side, side);
    pixmap.setDevicePixelRatio(scale);
    pixmap.fill(Qt::transparent);
    QPainter painter(&pixmap);
    painter.setRenderHint(QPainter::Antialiasing);
    painter.translate(12.5, 12.5);
    for (int pass = 0; pass < 2; ++pass) {
        painter.setPen(QPen(pass ? QColor("#f6ffff") : QColor(10, 20, 28, 230), pass ? 1.5 : 3.5,
                            Qt::SolidLine, Qt::RoundCap));
        for (int i = 0; i < 4; ++i) {
            painter.drawLine(4, 0, 9, 0);
            painter.rotate(90);
        }
        painter.drawPoint(0, 0);
    }
    painter.end();
    return QCursor(pixmap, 12, 12);
}
} // namespace
Box View::planeBox() const {
    Pos extent(9);
    extent[planeAxis] = 0;
    return {planeOrigin, planeOrigin + extent};
}
void View::setPlane(int axis, bool align) {
    if (axis != planeAxis)
        cancel();
    planeAxis = axis;
    if (align) {
        setFreeCam(false);
        ortho = true;
        angle(axis == 0 ? 1.57079633f : 0, axis == 1 ? 1.57079633f : 0);
    }
    updatePlane();
}
void View::setDepth(int value) {
    if (planeAxis == 1) {
        layer(value, cut);
        return;
    }
    planeOrigin[planeAxis] = value;
    updatePlane();
}
void View::resetPlanes() {
    stopNavigation();
    planeOrigin = {};
    planeAxis = 1;
    mirrorTwice = {};
    mirrorX = mirrorZ = false;
    over = false;
    cursorPos = {-1, -1};
    layer(0, false);
}
void View::layer(int y, bool clip) {
    if (cut != clip || (cut && planeOrigin.y != y))
        rebuild = true;
    planeOrigin.y = y;
    cut = clip;
    updatePlane();
}
void View::updatePlane() {
    if (planeChanged)
        planeChanged();
    refreshHover();
    update();
}
void View::setTool(Tool t) {
    cancel();
    tool = t;
    setCursor(t == Tool::Hand ? Qt::OpenHandCursor : Qt::CrossCursor);
    refreshHover();
    update();
}
void View::stopNavigation(bool stopFlight) {
    pan = orbit = false;
    navigationButton = Qt::NoButton;
    if (stopFlight) {
        // A held arrow must not start moving the selection when flight ends.
        ignoreRepeats.unite(held);
        held.clear();
        alternateTool = space = false;
        speedSteps = 0;
        fly.stop();
    }
    setCursor(tool == Tool::Hand ? Qt::OpenHandCursor : Qt::CrossCursor);
}
void View::setFreeCam(bool enabled) {
    if (enabled == freeCam)
        return;
    finishStroke();
    if (movingDetail >= 0)
        cancel();
    if (enabled)
        ortho = false;
    freeCam = enabled;
    stopNavigation();
    refreshHover();
    if (freeCamChanged)
        freeCamChanged();
    update();
}
void View::cancel() {
    confirmation.invalidate();
    confirmedAt = {-1, -1};
    fade.stop();
    lastStamp.clear();
    movingDetail = -1;
    showFootprint(nullptr);
    if (dragging) {
        w.cancel();
        dragging = Qt::NoButton;
        erasing = false;
    }
    anchor.reset();
    eraseAnchor = false;
    refreshHover();
    update();
}
namespace {
struct Ray {
    V3 origin, direction;
};
Ray screenRay(View &v, QPoint pt) {
    const auto offset = ((float(pt.x()) + .5f - v.width() * .5f) * v.right +
                         (v.height() * .5f - float(pt.y()) - .5f) * v.up) *
                        (2.f * v.halfSpan() / std::max(1, v.height()));
    return v.ortho ? Ray{v.eye + offset * v.distance, v.forward}
                   : Ray{v.eye, glm::normalize(v.forward + offset)};
}
} // namespace

int View::pickedObject(QPoint screen) {
    camera();
    auto [origin, dir] = screenRay(*this, screen);
    for (int i = 0; i < 3; i++)
        if (std::abs(dir[i]) < 1e-8f)
            dir[i] = 1e-8f;
    auto interval = [&](Box b) {
        auto a = (V3(b.lo) - origin) / dir, z = (V3(b.hi) + 1.f - origin) / dir;
        auto lo = glm::min(a, z), hi = glm::max(a, z);
        float start = std::max({0.f, lo.x, lo.y, lo.z});
        return start <= std::min({hi.x, hi.y, hi.z}) ? start : std::numeric_limits<float>::infinity();
    };
    float best = hit.found ? interval({hit.p, hit.p}) + .001f : std::numeric_limits<float>::infinity();
    int picked = -1;
    for (int i = 0; i < int(w.entities.list.size()); i++) {
        auto b = entityFootprint(w.entities.list[i]);
        if (!b.valid() || (cut && b.lo.y > planeOrigin.y))
            continue;
        auto distance = interval(b);
        if (distance < best) {
            picked = i;
            best = distance;
        }
    }
    return picked;
}

void View::showFootprint(const Tag *object) {
    detailPreview = {};
    detailSupport.reset();
    detailIssue.clear();
    if (object) {
        auto p = entityCell(*object);
        detailPreview = entityFootprint(*object);
        detailSupport = entitySupport(*object);
        if (!p || !detailPreview.valid() || !legal(detailPreview.hi) || !legal(detailPreview.lo))
            detailIssue = "Move the object inside the project.";
        else if (cut && detailPreview.hi.y > planeOrigin.y)
            detailIssue = "Raise Clip Y to show the full object.";
        else {
            auto stand = object->text("id").endsWith("armor_stand");
            detailPreview.each([&](Pos q) {
                if (isProtected(survey.get(), q))
                    detailIssue = "Protected cell at " + coords(q, ", ");
                else if ((detailSupport || stand) && siteBlock(w, survey.get(), q))
                    detailIssue = "Occupied cell at " + coords(q, ", ");
                else if (detailSupport && (!stand || q == *p)) {
                    auto support = *detailSupport + q - *p;
                    if (!siteBlock(w, survey.get(), support))
                        detailIssue = "Missing support at " + coords(support, ", ");
                }
            });
        }
    }
    update();
}

void View::dragDetail(QPoint screen) {
    if (movingDetail < 0 || movingDetail >= int(w.entities.list.size()))
        return;
    const auto &original = w.entities.list[movingDetail];
    auto point = entityCell(original);
    if (!point)
        return;
    auto first = screenRay(*this, detailPress), last = screenRay(*this, screen);
    V3 pivot = V3(*point) + .5f;
    float worldPerPixel =
        2.f * halfSpan() * (ortho ? distance : glm::dot(pivot - eye, forward)) / std::max(1, height());
    if (detailVertical)
        detailDelta = {0, qRound((detailPress.y() - screen.y()) * worldPerPixel), 0};
    else if (std::abs(first.direction.y) > .04f && std::abs(last.direction.y) > .04f &&
             first.direction.y * last.direction.y > 0) {
        auto flat = [&](Ray ray) {
            return ray.origin + ray.direction * ((pivot.y - ray.origin.y) / ray.direction.y);
        };
        detailDelta = Pos(glm::round(flat(last) - flat(first)));
    } else
        detailDelta = Pos(glm::round(right * (worldPerPixel * (screen.x() - detailPress.x()))));
    try {
        auto preview = shiftedEntity(original, detailDelta);
        showFootprint(&preview);
    } catch (const std::exception &ex) {
        detailIssue = ex.what();
    }
}

void View::releaseDetail(QPoint screen) {
    if (movingDetail >= int(w.entities.list.size())) {
        cancel();
        return;
    }
    dragDetail(screen);
    int index = std::exchange(movingDetail, -1);
    auto issue = detailIssue;
    auto target = detailPreview.lo;
    showFootprint(nullptr);
    if ((screen - detailPress).manhattanLength() < QApplication::startDragDistance()) {
        if (inspectDetail)
            inspectDetail(index, target);
    } else if (!issue.isEmpty())
        message(issue);
    else if (detailDelta != Pos(0)) {
        try {
            auto next = shiftedEntity(w.entities.list.at(index), detailDelta);
            w.begin("Move furnishing");
            w.active->allowDetailChange = true;
            w.entities.list.at(index) = std::move(next);
            finishEdit();
            changed();
        } catch (const std::exception &ex) {
            w.cancel();
            message(ex.what());
        }
    }
}
Hit View::trace(QPoint screen, bool plane) {
    camera();
    auto [origin, dir] = screenRay(*this, screen);
    float reach = (distance * 12 + (ortho ? 1000 : 3000)) / glm::dot(dir, forward);
    Hit result;
    Pos normal = dragging ? planeNormal : dirs[planeAxis * 2];
    int axis = normal.x ? 0 : normal.y ? 1 : 2;
    // Keep the *contact* plane through the press, including inset surfaces.
    // Using the cell center instead shifts a grazing stroke by several cells.
    if (std::abs(dir[axis]) >= .001f) {
        float h = dragging ? strokeContact[axis] : depth();
        float t = (h - origin[axis]) / dir[axis];
        if (t >= 0 && t <= reach) {
            V3 point = origin + dir * t;
            point[axis] = h;
            auto p = Pos(glm::floor(point));
            p[axis] = dragging ? start[axis] : depth();
            if (legal(p) && (!cut || p.y <= planeOrigin.y))
                result = {p, normal, false, true, point};
        }
    }
    if (dragging || (w.chunks.empty() && (!survey || !showTerrain)) || plane)
        return result;
    auto bounds = visibleBounds();
    if (cut)
        bounds.hi.y = std::min(bounds.hi.y, planeOrigin.y);
    if (!bounds.valid())
        return result;
    auto safe = dir;
    for (int i = 0; i < 3; i++)
        if (std::abs(safe[i]) < 1e-8f)
            safe[i] = 1e-8f;
    auto a = (V3(bounds.lo) - origin) / safe, b = (V3(bounds.hi) + 1.f - origin) / safe;
    auto near = glm::min(a, b), far = glm::max(a, b);
    float enter = std::max({near.x, near.y, near.z, 0.f}), exit = std::min({far.x, far.y, far.z, reach});
    if (exit <= enter)
        return result;
    Pos p = glm::clamp(Pos(glm::floor(origin + dir * enter)), bounds.lo, bounds.hi);
    auto step = Pos(glm::sign(safe));
    auto delta = glm::abs(1.f / safe);
    auto next = (V3(p + glm::max(step, Pos(0))) - origin) / safe;
    for (int i = 0; i < 100000 && bounds.has(p); i++) {
        Aim aim;
        if (aimAtBlock(assets, origin, dir, p, visibleBlock(p), reach, aim))
            return {p, aim.normal, true, true, aim.point, aim.surface};
        int side = next.x < next.y ? (next.x < next.z ? 0 : 2) : (next.y < next.z ? 1 : 2);
        if (next[side] > exit)
            break;
        p[side] += step[side];
        next[side] += delta[side];
    }
    return result;
}
void View::refreshHover(Qt::KeyboardModifiers modifiers) {
    // A previous miss may become a hit as the view or model changes.
    if (!play && !orbit && !pan && rect().contains(cursorPos))
        aimTool(cursorPos, modifiers);
}
void View::aimTool(QPoint p, Qt::KeyboardModifiers modifiers, Qt::MouseButton button) {
    cursorPos = p;
    if (modifiers || (p - confirmedAt).manhattanLength() > 3)
        confirmedAt = {-1, -1};
    axisHover = -1;
    if (!dragging && !pan && !orbit) {
        cameraAxes();
        for (int i = 0; i < 3; ++i)
            if (QLineF(tip(this, dirs[2 * i]), p).length() < 13) {
                axisHover = i;
                break;
            }
        auto shape = axisHover >= 0                ? Qt::PointingHandCursor
                     : tool == Tool::Hand || space ? Qt::OpenHandCursor
                                                   : Qt::BitmapCursor;
        if (shape == Qt::BitmapCursor) {
            if (cursor().shape() != shape || cursor().pixmap().devicePixelRatioF() != devicePixelRatioF())
                setCursor(precisionCursor(devicePixelRatioF()));
        } else if (cursor().shape() != shape)
            setCursor(shape);
    }
    bool shape = tool >= Tool::Line && tool <= Tool::Sphere;
    if (!dragging) {
        sampling = tool == Tool::Pick || (modifiers & Qt::AltModifier);
        // Hover previews placement. A left press in Build targets the hit
        // itself, even if placing against that face would be blocked.
        erasing = !sampling &&
                  (tool == Tool::Erase || (tool == Tool::Build && button == Qt::LeftButton) ||
                   (shape && anchor && eraseAnchor) ||
                   ((tool == Tool::Paint || shape || tool == Tool::Fill) && alternateAction(modifiers)));
        throughPlane = !sampling && tool != Tool::Fill && (modifiers & Qt::ControlModifier);
        brushId = selected;
        mergeSource = 0;
        strokeHeading.reset();
    }
    hit = axisHover < 0 && rect().contains(p) ? trace(p, throughPlane) : Hit{};
    over = hit.valid;
    focus = hit.p;
    // Keep an invalid stamp highlighted while the pointer moves within
    // the same cell. The next actual step replaces its plan in applyBrush.
    if (!dragging || !over || focus != prev) {
        placementIssue.clear();
        brushPreview.clear();
    }
    try {
        if (over && !dragging && !sampling) {
            if (hit.found && !erasing && (tool == Tool::Build || tool == Tool::Paste || shape)) {
                focus += hit.n;
                // Direct, single-block building can follow the face. A typed,
                // rotated or sampled state always wins over automatic alignment.
                if (tool == Tool::Build && !radius && autoOrient && !nameOf(selected).contains('[')) {
                    auto plan = planPlacement(
                        hit.p, hit.n, hit.point, forward, selected, [this](Pos q) { return visibleBlock(q); },
                        PlacementRules::Editor);
                    if (plan.id) {
                        focus = plan.p;
                        brushId = plan.id;
                        if (focus == hit.p)
                            mergeSource = visibleBlock(focus);
                        else if (isBuildStair(brushId) || nameOf(selected).endsWith("_door") ||
                                 nameOf(selected).endsWith("lantern"))
                            strokeHeading = forward;
                    }
                }
            }
            if (cut && focus.y > planeOrigin.y)
                placementIssue = "Above Clip Y. Press Y to show all layers.";
            else if (!legal(focus))
                placementIssue = "Outside project limits";
            else if (tool == Tool::Paste && cut && previewBox().hi.y > planeOrigin.y)
                placementIssue = "Paste extends above Clip Y. Press Y to show all layers.";
            else if (tool == Tool::Fill &&
                     (!hit.found || !w.get(hit.p) || (w.selection && !w.selection->has(hit.p))))
                placementIssue = w.selection ? "Choose a design block inside the selection"
                                             : "Choose a design block to fill";
            else if (singleBrush())
                planBrush(focus);
        }
    } catch (const std::exception &ex) {
        placementIssue = ex.what();
        brushPreview.clear();
    }
    if (hoverChanged)
        hoverChanged();
}
// Resolve a whole stamp before writing any cells. The first click and every
// interpolated step share the same protection, mirror and pair checks.
void View::planBrush(Pos p) {
    placementIssue.clear();
    brushPreview.clear();
    Id stamp = erasing ? 0 : brushId;
    if (dragging && strokeHeading && p != start) {
        // Move the original contact along the drawing plane. Re-evaluate
        // the neighbors here, keeping the pressed half and direction fixed.
        // Occupancy is checked below, including when retracing this stroke.
        auto plan = planPlacement(
            p - planeNormal, planeNormal, strokeContact + V3(p - start), *strokeHeading, selected,
            [this, p](Pos q) { return q == p ? Id{} : visibleBlock(q); }, PlacementRules::Editor);
        if (plan.id && plan.p == p)
            stamp = plan.id;
    }
    auto matchesSource = [&](Pos q) {
        auto old = visibleBlock(q);
        return old == mergeSource || (mergeSource && old && base(nameOf(old)) == base(nameOf(mergeSource)) &&
                                      stateDefaults(old) == stateDefaults(mergeSource));
    };
    brushCells(
        p, stamp, tool == Tool::Paint,
        [&](Pos q, Id id) {
            if (!legal(q))
                placementIssue = "Outside project limits";
            else if (isProtected(survey.get(), q))
                placementIssue = "This cell is protected";
            else if (brushPreview.contains(q) && brushPreview.at(q) != id)
                placementIssue = "Mirrored blocks overlap. Move the mirror plane.";
            else if (tool == Tool::Build && !erasing && !throughPlane && !matchesSource(q)) {
                // Going back over an earlier stamp should feel like retracing
                // a pencil line, even after a fence grew arms in this stroke.
                auto old = visibleBlock(q);
                if (dragging && (old == id || (autoConnects(id) && base(nameOf(old)) == base(nameOf(id)))))
                    return;
                placementIssue = mergeSource ? "Merge needs a matching block"
                                             : "Occupied. Ctrl + right-click the grid to replace.";
            } else
                brushPreview[q] = id;
        },
        true, &placementIssue);
    if (connectBlocks && placementIssue.isEmpty())
        previewConnections(brushPreview, [this](Pos q) { return visibleBlock(q); });
}
Box View::previewBox() const {
    if (tool == Tool::Paste)
        return {focus, focus + clipboard.size - 1};
    if (anchor) {
        Box b(*anchor, focus);
        if (tool >= Tool::Box && tool <= Tool::Sphere && b.size()[planeAxis] == 1)
            b.hi[planeAxis] += heightBlocks - 1;
        return b;
    }
    int r = tool == Tool::Build || tool == Tool::Erase || tool == Tool::Paint ? radius : 0;
    return {focus - r, focus + r};
}
void View::writeBrushCell(Pos q, Id v) {
    Id old = visibleBlock(q);
    bool terrain = survey && showTerrain && !w.get(q) && old;
    if (terrain && !v)
        w.intent.mark({q, q}, true);
    auto tile = compatibleTile(old, v, terrain ? survey->terrain.tile(q) : w.tile(q));
    w.put(q, v, tile ? &*tile : nullptr);
    if (connectBlocks && singleBrush())
        connectAt(q);
}
void View::modify(Pos p, Id id, bool paintOnly) {
    brushCells(p, id, paintOnly, [&](Pos q, Id v) { writeBrushCell(q, v); });
}
void View::applyBrush(Pos p, std::optional<Pos> previous) {
    if (dragging && singleBrush()) {
        planBrush(p);
        if (!placementIssue.isEmpty()) {
            skipped = placementIssue;
            return;
        }
        lastStamp.clear();
        Id contact = 0;
        bool review = false;
        for (auto [cell, id] : brushPreview) {
            Id old = visibleBlock(cell);
            if (Id model = id ? id : old)
                lastStamp[cell] = model;
            if (old != id) {
                contact = id ? id : old;
                review |= w.tile(cell) != nullptr || (survey && survey->terrain.get(cell));
            }
            writeBrushCell(cell, id);
        }
        // A slow stroke should sound as each new block appears. Collapse
        // fast interpolated steps, and defer edits needing review to commit.
        if (contact) {
            strokeMaterial = contact;
            if (playImpact && !review && (!lastImpact.isValid() || lastImpact.elapsed() >= 72)) {
                playImpact(contact, erasing);
                lastImpact.start();
            }
        }
        return;
    }
    auto put = [&](Pos q) { modify(q, erasing ? 0 : dragging ? brushId : selected, tool == Tool::Paint); };
    if (!radius || !previous || mirrorsTool()) {
        shape({p - radius, p + radius}, roundBrush ? Tool::Sphere : Tool::Box, false, put);
        return;
    }
    // Consecutive stamps overlap almost entirely. Subtract the last X span
    // from each scanline, using the same cell-center test as shape().
    auto halfSpan = [&](Pos center, int y, int z) {
        return brushHalfSpan(radius, roundBrush, y - center.y, z - center.z);
    };
    for (int y = p.y - radius; y <= p.y + radius; ++y)
        for (int z = p.z - radius; z <= p.z + radius; ++z) {
            int now = halfSpan(p, y, z), old = halfSpan(*previous, y, z);
            for (int x = p.x - now; x <= p.x + now; ++x) {
                if (std::abs(previous->x - x) <= old)
                    x = previous->x + old;
                else
                    put({x, y, z});
            }
        }
}
void View::finishShape() {
    auto box = previewBox();
    if (tool == Tool::Select)
        w.selection = box;
    else {
        auto previous = w.revision;
        w.begin(tool == Tool::Line ? "Line" : "Shape");
        auto put = [&](Pos p) { modify(p, erasing ? 0 : selected); };
        if (tool == Tool::Line)
            line(*anchor, focus, put);
        else
            shape(box, tool, hollow, put, planeAxis);
        finishEdit();
        if (w.revision != previous) {
            confirmPlacement(box, erasing);
            if (playImpact)
                playImpact(selected, erasing);
        }
    }
    anchor.reset();
    eraseAnchor = false;
    changed();
    update();
}
void View::mousePressEvent(QMouseEvent *e) {
    if (dragging || pan || orbit || movingDetail >= 0)
        return;
    setFocus();
    lastMouse = e->position();
    auto point = e->pos();
    const auto button = e->button();
    const auto modifiers = e->modifiers();
    camera();
    if (button == Qt::LeftButton) {
        for (int i = 0; i < 3; i++)
            if (QLineF(tip(this, dirs[2 * i]), point).length() < 13) {
                setPlane(i, true);
                return;
            }
    }
    const bool build = tool == Tool::Build;
    const bool middleButton = button == Qt::MiddleButton;
    const bool rightButton = button == Qt::RightButton;
    if (space || (middleButton && (!build || modifiers.testFlag(Qt::ControlModifier))) ||
        (rightButton && !build && !freeCam && modifiers.testFlag(Qt::ShiftModifier))) {
        navigationButton = button;
        pan = true;
        setCursor(Qt::ClosedHandCursor);
        return;
    }
    if (middleButton || (rightButton && (!build || modifiers.testFlag(Qt::AltModifier))) ||
        tool == Tool::Hand) {
        navigationButton = button;
        orbit = true;
        setCursor(Qt::ClosedHandCursor);
        return;
    }
    if (button != Qt::LeftButton && !(build && rightButton))
        return;
    aimTool(point, modifiers, button);
    if (tool == Tool::Detail && !sampling) {
        erasing = false;
        movingDetail = pickedObject(point);
        if (movingDetail >= 0) {
            detailPress = point;
            detailVertical = alternateAction(modifiers);
            dragDetail(point);
        } else if (over && inspectDetail)
            inspectDetail(-1, hit.p);
        return;
    }
    // Missing a partial block can still intersect its cell on the grid.
    // Only an explicit grid edit should break a block the ray missed.
    if (build && erasing && !radius && !throughPlane && !hit.found)
        return;
    if (!over) {
        message("No surface here. Align a workplane with F2, F3 or F4.");
        return;
    }
    if (!placementIssue.isEmpty()) {
        message(placementIssue);
        return;
    }
    try {
        if (sampling) {
            if (hit.found)
                picked(visibleBlock(hit.p));
            else
                message("Aim at a block to sample it");
            return;
        }
        if (tool == Tool::Fill) {
            if (hit.found && (!w.selection || w.selection->has(hit.p))) {
                w.begin("Flood fill");
                {
                    QScopedValueRollback restoreSelection(w.selection);
                    if (cut) {
                        if (!w.selection)
                            w.selection = w.bounds();
                        w.selection->hi.y = std::min(w.selection->hi.y, planeOrigin.y);
                    }
                    flood(w, hit.p, erasing ? 0 : selected);
                }
                finishEdit();
                changed();
            } else
                message("Pick a connected block inside the selection");
        } else if (tool == Tool::Paste) {
            auto previous = w.revision;
            w.begin("Paste");
            clipboard.stamp(w, focus, includeAir, true, includeParts);
            w.selection = previewBox();
            finishEdit();
            if (w.revision != previous)
                confirmPlacement(previewBox(), false);
            changed();
        } else if (twoPoints(tool)) {
            if (anchor)
                finishShape();
            else {
                anchor = focus;
                eraseAnchor = erasing;
            }
        } else {
            dragging = button;
            confirmation.invalidate();
            fade.stop();
            strokeGap = false;
            skipped.clear();
            planeNormal = hit.n;
            strokeContact = hit.point;
            prev = start = focus;
            lastImpact.invalidate();
            strokeMaterial = erasing ? visibleBlock(focus) : brushId;
            w.begin(erasing ? "Erase" : tool == Tool::Paint ? "Paint" : "Build");
            applyBrush(focus);
            if (hoverChanged)
                hoverChanged();
        }
    } catch (const std::exception &ex) {
        cancel();
        w.cancel();
        message(ex.what());
    }
    update();
}
void View::moveTool(QPoint p, Qt::KeyboardModifiers modifiers) {
    if (movingDetail >= 0) {
        cursorPos = p;
        camera();
        dragDetail(p);
        return;
    }
    aimTool(p, modifiers);
    if (dragging && !over)
        strokeGap = true;
    if (dragging && over && (strokeGap || prev != focus)) {
        try {
            if (strokeGap)
                applyBrush(focus);
            else if (glm::length(V3(focus - prev)) < 512) {
                auto previous = prev;
                line(prev, focus, [&](Pos q) {
                    if (q != previous) {
                        applyBrush(q, previous);
                        previous = q;
                    }
                });
            } else {
                skipped = "Long jump skipped. Use Line for spans of 512 blocks or more.";
                applyBrush(focus);
            }
            strokeGap = false;
            prev = focus;
        } catch (const std::exception &ex) {
            cancel();
            message(ex.what());
        }
    }
}
void View::mouseMoveEvent(QMouseEvent *e) {
    if (pan) {
        auto diff = e->pos() - lastMouse.toPoint();
        target +=
            (-right * float(diff.x()) + up * float(diff.y())) * (distance * 2.f * halfSpan() / height());
    } else if (orbit)
        turnMouse(e->position() - lastMouse);
    else
        moveTool(e->pos(), e->modifiers());
    lastMouse = e->position();
    update();
}
void View::finishEdit() {
    try {
        if (commitEdit)
            commitEdit();
        else {
            reconcileConnections();
            w.commit();
        }
    } catch (const std::exception &ex) {
        w.cancel();
        if (message)
            message(ex.what());
    }
}
void View::finishStroke() {
    if (!dragging)
        return;
    auto previous = w.revision;
    bool erase = erasing;
    dragging = Qt::NoButton;
    erasing = false;
    finishEdit();
    if (w.revision != previous) {
        if (placementIssue.isEmpty() && (!singleBrush() || !lastStamp.empty()))
            confirmPlacement({prev - radius, prev + radius}, erase);
        if (playImpact && !lastImpact.isValid())
            playImpact(strokeMaterial, erase);
        if (!skipped.isEmpty() && message)
            message("Skipped cells   ·   " + skipped);
    }
    changed();
}
void View::mouseReleaseEvent(QMouseEvent *e) {
    if (e->button() == Qt::LeftButton && movingDetail >= 0)
        releaseDetail(e->pos());
    if (dragging) {
        if (e->button() != dragging)
            return;
        // Some window systems coalesce every move between a press and a
        // quick release. Include the release point in this undo transaction.
        if (cursorPos != e->pos())
            moveTool(e->pos(), e->modifiers());
        finishStroke();
    }
    if (e->button() == navigationButton) {
        if (orbit && e->position() != lastMouse)
            turnMouse(e->position() - lastMouse);
        stopNavigation(!freeCam);
    }
    aimTool(e->pos(), e->modifiers());
    update();
}
void View::wheelEvent(QWheelEvent *e) {
    float steps = e->angleDelta().y() ? e->angleDelta().y() / 120.f : e->pixelDelta().y() / 80.f;
    if (!steps)
        return;
    auto pos = e->position().toPoint();
    if (freeCam) {
        if (e->modifiers() & Qt::ControlModifier) {
            speedSteps += steps;
            int change = int(speedSteps);
            speedSteps -= change;
            int next = std::clamp(flightSpeed + change, 1, maxFlightSpeed);
            if (next != flightSpeed) {
                flightSpeed = next;
                if (speedChanged)
                    speedChanged();
            }
            return;
        }
        cameraAxes();
        target += forward * (flightSpeed * .1f * steps);
        if (!orbit && !pan)
            moveTool(pos, e->modifiers());
        update();
        return;
    }
    // Measure the zoom step from the surface, even when the orbit pivot is
    // behind a wall. Move along the pick ray so the same texel stays pointed at.
    camera();
    float before = distance;
    if (!ortho) {
        auto surface = trace(pos);
        if (surface.valid) {
            float depth = glm::dot(surface.point - eye, forward);
            before = std::clamp(depth, .45f, 2.f * distance);
            target = eye + forward * before;
        }
    }
    distance = std::clamp(before * std::pow(.85f, steps), .45f, 10000000.f);
    target += (right * (pos.x() + .5f - width() * .5f) + up * (height() * .5f - pos.y() - .5f)) *
              ((before - distance) * 2.f * halfSpan() / std::max(height(), 1));
    if (!orbit && !pan)
        moveTool(pos, e->modifiers());
    update();
}
bool View::flightKey(const QKeyEvent *e) const {
    int key = e->key();
    if (key == Qt::Key_Shift || key == Qt::Key_Space)
        return freeCam && !(e->modifiers() & (Qt::ControlModifier | Qt::MetaModifier));
    if (key == Qt::Key_Q || key == Qt::Key_E)
        return orbit; // Keep E available for the Erase tool.
    if (arrowKeys.contains(key))
        return freeCam && !(e->modifiers() & Qt::AltModifier);
    return (orbit || freeCam) && flyKeys.contains(key);
}
void View::keyPressEvent(QKeyEvent *e) {
    int key = e->key();
    if (key == Qt::Key_Space && !freeCam) {
        space = true;
        refreshHover();
        update();
    } else if (freeCam && key == Qt::Key_Q && !orbit && !e->isAutoRepeat()) {
        alternateTool = true;
        refreshHover();
        update();
    } else if (flightKey(e)) {
        if (e->isAutoRepeat())
            return;
        held.insert(key);
        if (!fly.isActive()) {
            flightClock.start();
            advanceFlight(fly.interval() * .001f);
            fly.start();
        }
    } else
        QOpenGLWidget::keyPressEvent(e);
}
void View::keyReleaseEvent(QKeyEvent *e) {
    if (e->isAutoRepeat())
        return;
    if ((e->key() == Qt::Key_Space && space) || (e->key() == Qt::Key_Q && alternateTool)) {
        if (e->key() == Qt::Key_Space)
            space = false;
        else
            alternateTool = false;
        refreshHover();
        update();
    }
    ignoreRepeats.remove(e->key());
    held.remove(e->key());
    if (held.empty())
        fly.stop();
}
void View::leaveEvent(QEvent *) {
    if (dragging)
        strokeGap = true;
    axisHover = -1;
    confirmedAt = {-1, -1};
    cursorPos = {-1, -1};
    over = false;
    update();
    if (hoverChanged)
        hoverChanged();
}
void View::focusOutEvent(QFocusEvent *) {
    if (movingDetail >= 0)
        cancel();
    stopNavigation();
    finishStroke();
}
void View::paintOverlay(QPainter &p) {
    p.setRenderHint(QPainter::Antialiasing);
    auto project = [&](V3 v) {
        auto q = vp * glm::vec4(v, 1);
        return QPointF((1 + q.x / q.w) * width() * .5, (1 - q.y / q.w) * height() * .5);
    };
    auto wire = [&](Box b, QColor color, bool fill = false) {
        QPointF pts[8];
        for (int i = 0; i < 8; i++) {
            V3 v = V3(b.lo) + V3(b.size()) * V3(i & 1, (i >> 1) & 1, (i >> 2) & 1);
            if (glm::dot(v - eye, forward) < .02f)
                return;
            pts[i] = project(v);
        }
        if (fill) {
            auto tint = color;
            tint.setAlpha(32);
            p.setBrush(tint);
            p.setPen(Qt::NoPen);
            for (auto face : {QList<int>{0, 1, 3, 2}, QList<int>{0, 4, 5, 1}, QList<int>{0, 2, 6, 4}}) {
                QPolygonF poly;
                for (int i : face)
                    poly << pts[i];
                p.drawPolygon(poly);
            }
        }
        p.setBrush(Qt::NoBrush);
        for (int pass = 0; pass < 2; pass++) {
            p.setPen(QPen(pass ? color : QColor(0, 0, 0, 120), pass ? 1.4 : 3.3));
            for (int i = 0; i < 8; i++)
                for (int j : {1, 2, 4})
                    if (!(i & j))
                        p.drawLine(pts[i], pts[i | j]);
        }
    };
    for (auto p : peerCells)
        wire({p, p}, QColor("#75baff"));
    for (auto p : peerClashes)
        wire({p, p}, QColor("#ff6464"), true);
    if (!routePath.isEmpty()) {
        p.save();
        QPainterPath line;
        bool drawing = false;
        for (Pos cell : std::as_const(routePath)) {
            auto feet = V3(cell) + V3(.5f, .12f, .5f);
            if (glm::dot(feet - eye, forward) < .02f || (cut && cell.y > planeOrigin.y)) {
                drawing = false;
                continue;
            }
            if (drawing)
                line.lineTo(project(feet));
            else
                line.moveTo(project(feet));
            drawing = true;
        }
        p.setBrush(Qt::NoBrush);
        p.setPen(QPen(QColor("#162a2e"), 6));
        p.drawPath(line);
        p.setPen(QPen(mint, 3));
        p.drawPath(line);
        p.restore();
        for (auto cell : {routePath.first(), routePath.last()})
            wire({cell, cell}, mint, true);
    }
    for (auto cell : std::as_const(routeUncertain))
        wire({cell, cell}, QColor("#f5b455"), true);
    if (routeObstacle)
        wire({*routeObstacle, *routeObstacle}, QColor("#ff6869"), true);
    if (survey && showTerrain) {
        for (auto b : survey->protectedAreas)
            wire(b, QColor("#d090ff"));
        if (tool == Tool::Paste && over && clipboard.blocks.size() <= 100000) {
            int shown = 0;
            for (const auto &[local, id] : clipboard.blocks) {
                Pos p = focus + local;
                auto existing = visibleBlock(p);
                if (isProtected(survey.get(), p) || (existing && existing != id)) {
                    wire({p, p}, QColor("#ff685e"), true);
                    if (++shown == 64)
                        break;
                }
            }
        }
    }
    if (w.selection)
        wire(*w.selection, QColor("#ffcc68"), true);
    if (detailPreview.valid()) {
        wire(detailPreview, detailIssue.isEmpty() ? mint : QColor("#ff7972"), true);
        if (detailSupport)
            wire({*detailSupport, *detailSupport}, QColor("#70aaff"));
    }
    if (tool == Tool::Detail && movingDetail < 0 && over && !orbit && !pan) {
        auto object = pickedObject(cursorPos);
        if (object >= 0)
            wire(entityFootprint(w.entities.list[object]), mint, true);
        else
            wire({hit.p, hit.p}, mint, true);
    }
    const QColor coral("#ff8b80"), sky("#90c9ff"), gold("#ffcf77");
    if (confirmation.isValid()) {
        p.save();
        float t = std::clamp(confirmation.elapsed() / 165.f, 0.f, 1.f);
        p.setOpacity((1.f - t) * (1.f - t));
        auto color = removed ? coral : QColor("#cdffec");
        if (lastStamp.empty())
            wire(confirmed, color, true);
        else
            for (auto [cell, id] : lastStamp)
                outlineModel(p, cell, id, color, .21f);
        p.restore();
    }
    if (movingDetail >= 0)
        cursorLabel(p, detailIssue.isEmpty() ? "Move   " + coords(detailDelta, ", ") : detailIssue,
                    detailIssue.isEmpty() ? mint : coral);
    if (over && !orbit && !pan && !space && tool != Tool::Hand && (tool != Tool::Detail || sampling)) {
        auto b = previewBox();
        bool blocked = !placementIssue.isEmpty();
        auto tint = erasing || blocked         ? coral
                    : sampling || throughPlane ? sky
                    : tool == Tool::Select     ? gold
                                               : mint;
        auto existing = visibleBlock(focus);
        QString hint;
        if (sampling) {
            if (hit.found) {
                outlineModel(p, hit.p, existing, sky, .16f);
                hint = "Pick   ·   " + pretty(existing);
            }
        } else if (singleBrush() && !blocked) {
            if (dragging) {
                if (lastStamp.empty())
                    wire({focus, focus}, tint);
                else
                    for (auto [cell, id] : lastStamp)
                        outlineModel(p, cell, id, tint, .12f);
                if (start != focus)
                    hint = dims(Box(start, focus).size());
            } else {
                p.save();
                p.setOpacity(.32f + .68f * previewStrength());
                if (hit.found && !erasing && tool == Tool::Build)
                    outlineFace(p, hit.surface, hit.n, QColor(211, 255, 242, 165));
                for (auto [cell, id] : brushPreview) {
                    auto material = id ? id : visibleBlock(cell);
                    if (material)
                        outlineModel(p, cell, material, tint, erasing ? .13f : 0.f);
                    else
                        wire({cell, cell}, tint);
                }
                p.restore();
                if (tool == Tool::Paint && !existing)
                    hint = "Paint existing blocks";
                else if (tool == Tool::Build && !w.count && !survey && !erasing && !throughPlane)
                    hint = "Right-click to place   ·   " + pretty(brushId);
                else if (erasing && tool != Tool::Erase)
                    hint = existing ? "Erase   ·   " + pretty(existing) : "Erase";
                else if (mergeSource)
                    hint = "Merge   ·   " + pretty(brushId);
                else if (tool == Tool::Build && hit.found) {
                    hint = placementHint(brushId);
                    if (previewStrength() < .8f)
                        hint.clear();
                }
            }
        } else {
            // Outlines remain available even for edits too large for a textured preview.
            for (int mask = 0; mask < (mirrorsTool() ? 4 : 1); ++mask) {
                if (((mask & 1) && !mirrorX) || ((mask & 2) && !mirrorZ))
                    continue;
                auto reflect = [&](Pos pos) {
                    if (mask & 1)
                        pos.x = mirrorTwice.x - pos.x;
                    if (mask & 2)
                        pos.z = mirrorTwice.z - pos.z;
                    return pos;
                };
                if (anchor && tool == Tool::Line) {
                    p.setPen(QPen(tint, 2));
                    p.drawLine(project(V3(reflect(*anchor)) + .5f), project(V3(reflect(focus)) + .5f));
                } else {
                    Box copy(reflect(b.lo), reflect(b.hi));
                    if (!mask || copy != b) {
                        wire(copy, tint, true);
                        if (blocked && singleBrush() && pairBlocks && !erasing && tool == Tool::Build) {
                            auto pair = partner(brushId);
                            if (pair.other) {
                                Pos second = reflect(focus + pair.offset);
                                wire({second, second}, tint, true);
                            }
                        }
                    }
                }
            }
            if (anchor || tool == Tool::Paste || (radius && tool >= Tool::Build && tool <= Tool::Paint))
                hint = (erasing ? "Erase   ·   " : QString()) + dims(b.size());
            if (cut && b.hi.y > planeOrigin.y && tool != Tool::Select)
                hint += "   ·   Clipped at Y " + QString::number(planeOrigin.y);
            if (anchor) {
                wire({*anchor, *anchor}, tint);
                hint += "   ·   Esc cancels";
            }
        }
        if (throughPlane) {
            QString depthLabel = QString("Grid   %1 %2").arg(QString("XYZ").at(planeAxis)).arg(depth());
            if (!dragging && tool == Tool::Build && existing && !erasing)
                depthLabel += "   ·   Replace " + pretty(existing);
            hint = hint.isEmpty() ? depthLabel : depthLabel + "   ·   " + hint;
        }
        cursorLabel(p, blocked ? placementIssue : hint, tint);
    }
    QColor colors[] = {QColor("#fb7c81"), QColor("#85d698"), QColor("#70aaff")};
    if (axisHover >= 0)
        cursorLabel(p,
                    axisHover == 0   ? "Right   ·   YZ   ·   F4"
                    : axisHover == 1 ? "Top   ·   XZ   ·   F2"
                                     : "Front   ·   XY   ·   F3",
                    colors[axisHover]);
    QFont font = p.font();
    font.setPixelSize(11);
    font.setBold(true);
    p.setFont(font);
    for (int i = 0; i < 3; i++) {
        auto v = V3(dirs[i * 2]);
        auto end = tip(this, -v);
        p.setPen(QPen(colors[i].darker(155), 1.6));
        p.drawLine(center(this), end);
        p.setBrush(colors[i].darker(140));
        p.drawEllipse(end, 3.8, 3.8);
    }
    for (int i = 0; i < 3; i++) {
        auto end = tip(this, dirs[2 * i]);
        p.setPen(QPen(colors[i], 2));
        p.drawLine(center(this), end);
        p.setBrush(colors[i]);
        auto radius = i == axisHover ? 12. : 9.5;
        if (i == axisHover)
            p.setPen(QPen(Qt::white, 2));
        p.drawEllipse(end, radius, radius);
        p.setPen(QColor("#161d22"));
        p.drawText(QRectF(end.x() - 10, end.y() - 10, 20, 20), Qt::AlignCenter, QString("XYZ").mid(i, 1));
    }
}
