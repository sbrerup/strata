#include "architecture.h"
#include "details.h"
#include "editor.h"
#include "metadata.h"
#include "parts.h"
#include "planning.h"
#include "revisions.h"

namespace {
const QString dimensionsKey = "Dimensions";
struct Mapping {
    int a, oldLength, newLength, start, end, width;
    std::vector<int> original;
    std::vector<QList<int>> dest;
    Mapping(const Dimensions &d, ResizeResult &result)
        : a(d.axis), oldLength(d.area.size()[a]), newLength(d.length),
          start(d.mode == ResizeMode::Roof ? 0 : d.fixedStart),
          end(d.mode == ResizeMode::Roof ? 0 : d.fixedEnd), width(d.bay) {
        if (oldLength > 8192 || newLength > 8192 || newLength < 1 || start < 0 || end < 0 ||
            start + end >= std::min(oldLength, newLength))
            fail("Keep at least one editable column between the fixed ends. Maximum span is 8,192.");
        int n = oldLength - start - end, m = newLength - start - end;
        if (d.mode == ResizeMode::Repeat && (width < 1 || width > std::min(n, m)))
            fail("Choose a bay that fits between both ends.");
        if (d.mode == ResizeMode::Roof && (oldLength < 2 || newLength < 2))
            fail("Select the roof from eaves to ridge.");
        int extra = m - n;
        int pad = 0, left = 0;
        if (d.mode == ResizeMode::Repeat) {
            result.bays = m / width;
            result.leftover = m % width;
            if (extra > 0) {
                pad = extra % width;
                left = pad / 2;
            }
        }
        dest.resize(oldLength);
        for (int p = 0; p < newLength; ++p) {
            int src = p;
            if (p >= newLength - end)
                src = p - extra;
            else if (p >= start) {
                int j = p - start;
                if (d.mode != ResizeMode::Repeat)
                    src = start + std::min(n - 1, int((j + .5) * n / m));
                else if (extra < 0)
                    src = start + j;
                else if (j < left)
                    src = start;
                else if (j - left < n)
                    src = p - left;
                else if (j - left < n + extra - pad)
                    src = start + (j - left - n) % width;
                else
                    src = oldLength - end - 1;
            }
            dest[src].append(p);
            original.push_back(src);
        }
    }
};

Box intersection(Box a, Box b) {
    return a.intersects(b) ? Box(glm::max(a.lo, b.lo), glm::min(a.hi, b.hi)) : Box{};
}

// A selected strip can run through several bays with an independent section
// between them. Work in the picked occurrence's axes, even for rotated copies.
bool resizeLinked(const World &w, const Dimensions &d, const Mapping &m, ResizeResult &out) {
    if (d.detach)
        return false;
    int group = -1, picked = -1;
    for (int n = 0; n < w.parts.size(); ++n) {
        const auto &part = w.parts[n];
        if (part.copies.empty())
            continue;
        int first = -2;
        bool complete = true;
        for (int i = -1; i < part.copies.size(); ++i) {
            auto area = part.occurrence(i);
            if (first == -2 && area.intersects(d.area))
                first = i;
            complete &= d.area.has(area.lo) && d.area.has(area.hi);
        }
        if (first == -2 || complete)
            continue;
        if (group >= 0)
            fail("Select a matching section of one linked part at a time.");
        group = n;
        picked = first;
    }
    if (group < 0)
        return false;
    const auto &part = w.parts[group];
    auto &scene = out.model;
    auto &resized = scene.parts[group];
    auto frame = part.occurrence(picked);
    auto from = intersection(frame, d.area);
    int a = d.axis;
    if (from.size()[a] != m.oldLength)
        fail("Select the span within a single bay along the resize axis.");
    auto to = from;
    if (d.centerLinked && a != 1 && from != frame)
        to.lo[a] -= (m.newLength - m.oldLength) / 2;
    to.hi[a] = to.lo[a] + m.newLength - 1;
    if (std::max(from.volume(), to.volume()) * (1 + part.copies.size()) > 8000000)
        fail("Resize fewer than eight million cells across the linked copies.");
    out.area.lo[a] = to.lo[a];
    out.area.hi[a] = to.hi[a];
    if (int bookmark = sourcePart(w, d.area); bookmark >= 0 && w.parts[bookmark].copies.empty())
        scene.parts[bookmark].source = out.area;
    int basis = part.orientations.value(picked);
    int inverse = basis & 4 ? basis : (4 - basis) & 3;
    auto source = [&](Pos p) { return part.source.lo + orientedLocal(p - frame.lo, frame.size(), inverse); };
    for (int i = -1; i < part.copies.size(); ++i) {
        Box owner = part.occurrence(i);
        int orientation = part.orientations.value(i);
        int turn = composeOrientation(orientation, inverse);
        auto project = [&](Pos p) { return owner.lo + orientedLocal(p - frame.lo, frame.size(), turn); };
        Box previous(project(from.lo), project(from.hi)), next(project(to.lo), project(to.hi));
        if (owner.intersects(d.area) && previous != intersection(owner, d.area))
            fail("The selection crosses different sections of " + part.name +
                 ". Select the region in one occurrence to apply it to every copy.");
        auto extent = previous == owner ? next : owner;
        extent.add(next.lo);
        extent.add(next.hi);
        if (!legal(extent.lo) || !legal(extent.hi) || extent.volume() * part.copies.size() > 32000000)
            fail("The resized linked part would exceed the project limits.");
        if (extent != owner)
            extent.each([&](Pos p) {
                if (!owner.has(p) && (w.get(p) || w.intent.clears(p)))
                    fail("Extending " + part.name + " would cover a neighbor at " + coords(p, ", ") + ".");
            });
        auto offset = owner.lo - extent.lo;
        if (i < 0) {
            resized.source = extent;
            if (part.pivotTwice)
                resized.pivotTwice = part.pivot() + 2 * offset;
        } else {
            resized.copies[i] = extent.lo;
            if (resized.overrides.contains(i))
                for (auto &local : resized.overrides[i])
                    local = Box(local.lo + offset, local.hi + offset);
        }
        Box affected = previous;
        affected.add(next.lo);
        affected.add(next.hi);
        out.linkedRegions.append(affected);
        auto exceptions = part.overrides.value(i);
        auto keep = [&](Pos p) {
            return std::ranges::any_of(exceptions, [&](Box local) { return local.has(p - owner.lo); });
        };
        // Move each existing furnishing exactly once. A repeated tile or
        // object cannot safely be treated as ordinary wall material.
        auto step = project(from.lo + dirs[2 * a]) - project(from.lo);
        auto origin = project(from.lo);
        auto column = [&](Pos p) {
            auto q = (p - origin) * step;
            return q.x + q.y + q.z;
        };
        for (auto &obj : scene.entities.list) {
            auto p = entityCell(obj);
            if (!p || (!extent.has(*p) && !previous.has(*p)) || keep(*p))
                continue;
            if (!owner.has(*p) || (next.has(*p) && !previous.has(*p)))
                fail("An existing object occupies " + coords(*p, ", ") + ".");
            if (!previous.has(*p))
                continue;
            int src = column(*p);
            if (m.dest[src].size() != 1)
                fail("Keep the column with a furnishing at " + coords(*p, ", ") + " fixed.");
            auto move = step * (to.lo[a] - from.lo[a] + m.dest[src].first() - src);
            if (keep(*p + move))
                fail("A moved furnishing would enter a local exception.");
            obj = shiftedEntity(obj, move);
        }
        if (!w.intent.empty())
            scene.intent.mark(affected, false);
        for (auto local : exceptions) {
            auto region = intersection(affected, {owner.lo + local.lo, owner.lo + local.hi});
            if (!region.valid())
                continue;
            ++out.preserved;
            scene.intent.append(w.intent.clipped(region));
        }
        affected.each([&](Pos p) {
            if (keep(p))
                return;
            if (w.tile(p) && (!previous.has(p) || m.dest[column(p)].size() != 1))
                fail("Keep the furnished block at " + coords(p, ", ") + " fixed.");
            scene.put(p, 0);
        });
        // Read from the immutable source only. Local exceptions remain in
        // place and never become the template for a new column elsewhere.
        IntentRegion clears{{}, next};
        auto place = [&](Pos src, Pos dst) {
            auto q = project(dst);
            if (keep(q))
                return;
            auto p = source(src);
            auto id = w.get(p);
            auto tile = w.tile(p);
            std::optional<Tag> data;
            if (tile) {
                checkTileMove(*tile);
                data = *tile;
                if (orientation & 4)
                    data = transformedTile(*data, Transform::MirrorX);
                for (int turn = 0; turn < (orientation & 3); ++turn)
                    data = transformedTile(*data, Transform::Rotate);
            }
            if (id)
                scene.put(q, orientedState(id, orientation), data ? &*data : nullptr);
            else if (w.intent.clears(p)) {
                if (clears.mask.isEmpty())
                    clears.mask.resize(int(next.volume()));
                auto local = q - next.lo;
                auto size = next.size();
                clears.mask.setBit((local.y * size.z + local.z) * size.x + local.x);
            }
        };
        to.each([&](Pos dst) {
            auto src = dst;
            src[a] = from.lo[a] + m.original[dst[a] - to.lo[a]];
            place(src, dst);
        });
        if (!clears.mask.isEmpty())
            scene.intent.regions.append(std::move(clears));
    }
    out.links << QString("%1 · Source and %2 copies. Independent sections stay fixed.")
                     .arg(part.name)
                     .arg(part.copies.size());
    validateParts(scene.parts);
    validateSiteEdit(scene);
    return true;
}

class HandleView : public View {
  public:
    using View::View;
    Box area;
    QList<Box> regions;
    int axis = 0;
    int low = 0, high = 0;
    bool heldEnd = false;
    int mark = -1;
    QPointF base, direction;
    int starting = 0;
    std::function<void(int)> resizeTo;
    std::function<void(int, int)> markRegion;
    QPointF project(V3 p) const {
        auto q = vp * glm::vec4(p, 1);
        return {(1 + q.x / q.w) * width() * .5, (1 - q.y / q.w) * height() * .5};
    }
    QPointF handle(float at) const {
        auto middle = V3(area.lo) + V3(area.size()) * .5f;
        middle[axis] = area.lo[axis] + at;
        return project(middle);
    }
    void paintGL() override {
        View::paintGL();
        if (!area.valid())
            return;
        QPainter p(this);
        p.setRenderHint(QPainter::Antialiasing);
        p.setPen(QPen(QColor(119, 238, 210, 170), 1.5, Qt::DashLine));
        for (auto region : regions)
            for (int i = 0; i < 8; ++i) {
                auto corner = region.lo;
                for (int k = 0; k < 3; ++k)
                    if (i & (1 << k))
                        corner[k] = region.hi[k] + 1;
                for (int k = 0; k < 3; ++k)
                    if (!(i & (1 << k))) {
                        auto end = corner;
                        end[k] = region.hi[k] + 1;
                        p.drawLine(project(corner), project(end));
                    }
            }
        int n = area.size()[axis];
        auto segment = [&](int from, int to, QColor color) {
            p.setPen(QPen(color, 5, Qt::SolidLine, Qt::RoundCap));
            p.drawLine(handle(from), handle(to));
        };
        segment(0, low, QColor("#ffd188"));
        segment(low, n - high, QColor("#5ce9c2"));
        segment(n - high, n, QColor("#ffd188"));
        p.setPen(QPen(Qt::white, 2));
        p.setBrush(QColor("#157e6d"));
        p.drawEllipse(handle(n), 10, 10);
        p.setPen(Qt::white);
        p.drawText(handle(n) + QPointF(15, -4), QString::number(n));
    }
    void mousePressEvent(QMouseEvent *e) override {
        if (e->button() == Qt::LeftButton && area.valid()) {
            auto n = area.size()[axis];
            if (QLineF(handle(n), e->position()).length() < 18) {
                heldEnd = true;
                starting = n;
                base = e->position();
                direction = (handle(n) - handle(0)) / n;
                return;
            }
            if (e->modifiers() & Qt::ShiftModifier) {
                auto hit = trace(e->pos(), false);
                if (hit.found && area.has(hit.p))
                    mark = hit.p[axis] - area.lo[axis];
                return;
            }
        }
        View::mousePressEvent(e);
    }
    void mouseMoveEvent(QMouseEvent *e) override {
        if (heldEnd) {
            auto scale = QPointF::dotProduct(direction, direction);
            if (scale > .25)
                resizeTo(starting + qRound(QPointF::dotProduct(e->position() - base, direction) / scale));
            return;
        }
        View::mouseMoveEvent(e);
    }
    void mouseReleaseEvent(QMouseEvent *e) override {
        if (heldEnd) {
            heldEnd = false;
            return;
        }
        if (mark >= 0) {
            auto hit = trace(e->pos(), false);
            if (hit.found && area.has(hit.p))
                markRegion(mark, hit.p[axis] - area.lo[axis]);
            mark = -1;
            return;
        }
        View::mouseReleaseEvent(e);
    }
};
} // namespace

ResizeResult resizeDesign(const World &w, const Dimensions &d) {
    if (d.axis < 0 || d.axis > 2 || !d.area.valid() || (d.mode == ResizeMode::Roof && d.axis != 1))
        fail("Choose a valid resize axis.");
    ResizeResult result;
    Mapping m(d, result);
    int a = d.axis;
    auto b = d.area;
    auto next = b;
    next.hi[a] = next.lo[a] + m.newLength - 1;
    if (!legal(next.hi) || b.volume() > 8000000 || next.volume() > 8000000)
        fail("Resize a region under eight million cells.");
    result.area = next;
    auto &scene = result.model;
    scene = metadata::snapshot(w);
    if (resizeLinked(w, d, m, result))
        return result;
    auto shift = [&](int amount) {
        Pos delta{};
        delta[a] = amount;
        return delta;
    };
    auto index = [&](Pos p) { return p[a] - b.lo[a]; };
    auto movedBox = [&](Box old) {
        int l = index(old.lo), r = index(old.hi);
        if (m.dest[l].empty() || m.dest[r].empty())
            fail("A saved component would be cropped. Reduce the fixed ends or detach it.");
        auto p = old.lo, q = old.hi;
        p[a] = b.lo[a] + m.dest[l].first();
        q[a] = b.lo[a] + m.dest[r].last();
        return Box(p, q);
    };
    QList<Part> additional;
    // Source and linked occurrences must still agree after the same dimension edit.
    for (auto &part : scene.parts) {
        auto initial = part;
        // A run of one-column profiles grows by inserting new occurrences.
        // Expanding each profile's bounding box would merge adjacent links.
        if (!d.detach && !initial.copies.empty() && initial.source.size()[a] == 1 &&
            b.has(initial.source.lo) && b.has(initial.source.hi)) {
            Part extra;
            bool profiles = true;
            for (int i = 0; i < initial.copies.size(); ++i)
                profiles &= initial.occurrence(i).size()[a] == 1;
            if (profiles) {
                for (int i = -1; i < initial.copies.size(); ++i) {
                    auto old = initial.occurrence(i);
                    if (!b.has(old.lo) || !b.has(old.hi))
                        continue;
                    int column = index(old.lo);
                    auto &mapped = m.dest[column];
                    if (mapped.empty())
                        fail("The edit removes a linked profile of " + part.name +
                             ". Keep it fixed or detach.");
                    auto at = old.lo + shift(mapped.first() - column);
                    if (i < 0)
                        part.source = extra.source = {at, at + old.size() - 1};
                    else
                        part.copies[i] = at;
                    for (int k = 1; k < mapped.size(); ++k) {
                        auto pos = old.lo + shift(mapped[k] - column);
                        if (int o = initial.orientations.value(i)) {
                            part.orientations[part.copies.size()] = o;
                            extra.orientations[extra.copies.size()] = o;
                        }
                        part.copies.append(pos);
                        extra.copies.append(pos);
                    }
                }
                result.links << QString("%1 · %2 links kept, %3 new profiles")
                                    .arg(part.name)
                                    .arg(initial.copies.size())
                                    .arg(extra.copies.size());
                if (!extra.copies.empty())
                    additional.append(std::move(extra));
                continue;
            }
        }
        bool affected = false;
        for (int i = -1; i < initial.copies.size(); ++i) {
            auto area = initial.occurrence(i);
            if (!area.intersects(b))
                continue;
            if (!b.has(area.lo) || !b.has(area.hi)) {
                if (!initial.copies.empty() && !d.detach)
                    fail("The selection cuts through " + part.name +
                         ". Include the complete part or detach links.");
                continue;
            }
            if (d.detach && i >= 0)
                continue;
            auto nextPart = movedBox(area);
            if (i < 0) {
                part.source = nextPart;
                if (initial.pivotTwice) {
                    auto pivot = initial.pivot();
                    auto &mapped = m.dest[index(area.lo) + pivot[a] / 2];
                    if (mapped.empty())
                        fail("The pivot is in a removed column.");
                    pivot[a] = 2 * (b.lo[a] + mapped.first() - nextPart.lo[a]) + (pivot[a] & 1);
                    part.pivotTwice = pivot;
                }
            } else {
                part.copies[i] = nextPart.lo;
                auto regions = part.overrides.value(i);
                for (auto &exception : regions) {
                    Box absolute(exception.lo + area.lo, exception.hi + area.lo);
                    auto changed = movedBox(absolute);
                    exception = Box(changed.lo - nextPart.lo, changed.hi - nextPart.lo);
                }
                if (!regions.empty())
                    part.overrides[i] = regions;
            }
            affected = true;
        }
        if (!affected && !d.detach)
            continue;
        if (d.detach) {
            bool touches = false;
            for (int i = -1; i < initial.copies.size(); ++i)
                touches |= b.intersects(initial.occurrence(i));
            if (touches) {
                if (!part.copies.empty())
                    result.links << QString("Detach %1 · %2 links, %3 custom copies")
                                        .arg(part.name)
                                        .arg(part.copies.size())
                                        .arg(part.overrides.size());
                part.copies.clear();
                part.overrides.clear();
                part.orientations.clear();
                part.copyIds.clear();
            }
            continue;
        }
        for (int i = 0; i < initial.copies.size(); ++i) {
            auto before = initial.occurrence(i);
            auto after = before.intersects(b) ? movedBox(before) : before;
            if (part.occurrence(i) != after)
                fail("The new span changes the spacing of " + part.name +
                     ". Keep its bays fixed or detach the relationships.");
        }
    }
    int source = sourcePart(w, b);
    if (source < 0) {
        QString name;
        for (int n = 1;; n++) {
            name = "Span " + QString::number(n);
            if (std::ranges::none_of(scene.parts, [&](const Part &p) {
                    return p.name.compare(name, Qt::CaseInsensitive) == 0;
                }))
                break;
        }
        source = scene.parts.size();
        scene.parts.append({name, next, {}});
    }
    validateParts(scene.parts);
    scene.intent.mark(b, false);
    removeEntities(scene, b);
    w.visit(b, [&](Pos p, Id) { scene.put(p, 0); });
    for (int col = 0; col < m.newLength; ++col) {
        int src = m.original[col];
        if (w.intent.empty())
            break;
        Box slice = b;
        slice.lo[a] = slice.hi[a] = b.lo[a] + src;
        scene.intent.append(w.intent.clipped(slice, shift(col - src)));
    }
    auto put = [&](Pos q, Id id, const Tag *tile) {
        if (!b.has(q) && (w.get(q) || w.intent.clears(q)))
            fail("A neighboring design occupies " + coords(q, ", ") + ". Move it before extending.");
        scene.put(q, id, tile);
    };
    w.visit(b, [&](Pos p, Id id) {
        auto original = index(p);
        auto &target = m.dest[original];
        auto data = w.tile(p);
        if (data) {
            checkTileMove(*data);
            if (target.size() != 1)
                fail("The changed columns contain a furnished block at " + coords(p, ", ") +
                     ". Keep this column fixed.");
        }
        if (d.mode == ResizeMode::Roof && target.empty()) {
            int mapped = qRound(double(original) * (m.newLength - 1) / (m.oldLength - 1));
            auto q = p + shift(mapped - original);
            if (!scene.get(q))
                put(q, id, nullptr);
        }
        for (int value : target)
            put(p + shift(value - original), id, data);
    });
    for (const auto &entity : w.entities.list) {
        if (!entityInside(entity, b))
            continue;
        auto at = entityCell(entity);
        if (!at)
            fail("Unlocatable object inside span.");
        auto src = index(*at);
        if (m.dest[src].size() != 1)
            fail("A furnishing falls inside a repeated or removed column. Mark its location fixed.");
        Tag piece = Tag::array();
        piece.list.push_back(entity);
        stampEntities(scene, piece, shift(m.dest[src].first() - src), false);
    }
    // The added columns inherit the shared profile, never a repeated
    // occurrence's local exception. Original identifiers stay on their copies.
    for (const auto &part : additional)
        updateCopies(scene, part, false);
    validateSiteEdit(scene);
    Tag rule;
    rule["Axis"] = a;
    rule["Start"] = m.start;
    rule["End"] = m.end;
    rule["Bay"] = d.bay;
    rule["Mode"] = int(d.mode);
    auto &nested = rule["Children"] = Tag::array(8);
    for (const auto &part : scene.parts)
        if (part.uid != scene.parts[source].uid && next.has(part.source.lo) && next.has(part.source.hi))
            nested.list.emplace_back(part.uid);
    scene.extensions[dimensionsKey][scene.parts[source].uid] = std::move(rule);
    return result;
}
void showArchitecture(Editor &e) {
    if (!e.w.selection) {
        e.notify("Select a wall, building or roof first");
        return;
    }
    auto original = *e.w.selection;
    ResizeResult proposed;
    QDialog d(&e);
    if (e.testing)
        d.setAttribute(Qt::WA_DontShowOnScreen);
    d.setObjectName("dimensionDialog");
    d.setWindowTitle("Resize architecture");
    d.resize(QSize(970, 630).boundedTo(e.size() - QSize(32, 60)));
    auto layout = new QHBoxLayout(&d);
    auto view = new HandleView(proposed.model, e.assets);
    view->mouseSensitivity = e.v->mouseSensitivity;
    view->tool = Tool::Hand;
    view->message = [](QString) {};
    view->changed = [] {};
    view->hoverChanged = [] {};
    view->setMinimumSize(420, 420);
    layout->addWidget(view, 1);
    auto panel = new QVBoxLayout;
    panel->setContentsMargins(10, 12, 10, 12);
    layout->addLayout(panel);
    auto form = new QFormLayout;
    panel->addLayout(form);
    auto axis = new QComboBox;
    axis->setObjectName("resizeAxis");
    axis->addItems({"X  ·  Width", "Y  ·  Height", "Z  ·  Depth"});
    form->addRow("Axis", axis);
    auto mode = new QComboBox;
    mode->setObjectName("resizeMode");
    mode->addItems({"Repeat bays", "Stretch evenly", "Raise roof ridge"});
    form->addRow("Method", mode);
    auto field = [&](QString name, QString id) {
        auto n = new QSpinBox;
        n->setRange(0, 8192);
        n->setObjectName(id);
        n->setKeyboardTracking(false);
        form->addRow(name, n);
        return n;
    };
    auto start = field("Keep first", "fixedStart"), end = field("Keep last", "fixedEnd"),
         bay = field("Bay width", "bayWidth"), length = field("New length", "spanLength");
    length->setMinimum(1);
    bay->setMinimum(1);
    auto detach = new QCheckBox("Detach affected copy links");
    detach->setObjectName("detachCopies");
    auto center = new QCheckBox("Center linked section on resize");
    center->setObjectName("centerLinked");
    center->setChecked(true);
    Pos localSpan = original.size();
    auto partial = std::ranges::any_of(e.w.parts, [&](const Part &part) {
        if (part.copies.empty())
            return false;
        bool intersects = false, enclosed = true;
        for (int i = -1; i < part.copies.size(); ++i) {
            auto area = part.occurrence(i);
            if (!intersects && original.intersects(area))
                localSpan = intersection(original, area).size();
            intersects |= original.intersects(area);
            enclosed &= original.has(area.lo) && original.has(area.hi);
        }
        return intersects && !enclosed;
    });
    center->setVisible(partial);
    panel->addWidget(center);
    panel->addWidget(detach);
    auto tip = new QLabel("Shift-drag across the model to mark the editable span. Gold ends stay fixed. Drag "
                          "the green handle to resize. Orbit to adjust the view.");
    tip->setMaximumWidth(285);
    tip->setWordWrap(true);
    panel->addWidget(tip);
    auto info = new QLabel;
    info->setWordWrap(true);
    info->setMaximumWidth(295);
    info->setMinimumHeight(85);
    info->setObjectName("dimensionInfo");
    panel->addWidget(info);
    auto items = new QListWidget;
    items->setMaximumWidth(295);
    panel->addWidget(items);
    auto buttons = new QDialogButtonBox(QDialogButtonBox::Ok | QDialogButtonBox::Cancel);
    auto approve = buttons->button(QDialogButtonBox::Ok);
    approve->setText("Apply");
    panel->addWidget(buttons);
    QObject::connect(buttons, &QDialogButtonBox::accepted, &d, &QDialog::accept);
    QObject::connect(buttons, &QDialogButtonBox::rejected, &d, &QDialog::reject);
    bool setting = false;
    auto refresh = [&] {
        if (setting)
            return;
        auto method = ResizeMode(mode->currentIndex());
        auto a = axis->currentIndex();
        bool roof = method == ResizeMode::Roof;
        axis->setEnabled(!roof);
        start->setEnabled(!roof);
        end->setEnabled(!roof);
        bay->setEnabled(method == ResizeMode::Repeat);
        center->setEnabled(!detach->isChecked() && a != 1);
        approve->setEnabled(false);
        items->clear();
        try {
            proposed = resizeDesign(e.w, {original, a, start->value(), end->value(), bay->value(),
                                          length->value(), method, detach->isChecked(), center->isChecked()});
            auto materials = [&](const World &w) {
                QHash<Id, qint64> counts;
                auto add = [&](Box b) { w.visit(b, [&](Pos, Id id) { ++counts[id]; }); };
                if (proposed.linkedRegions.empty())
                    add({glm::min(original.lo, proposed.area.lo), glm::max(original.hi, proposed.area.hi)});
                else
                    for (auto b : proposed.linkedRegions)
                        add(b);
                return planMaterials(counts).inventory;
            };
            auto base = materials(e.w);
            auto spans = materials(proposed.model);
            for (const auto &link : proposed.links)
                items->addItem(link);
            items->setWordWrap(true);
            for (auto [k, count] : base.asKeyValueRange())
                spans[k] -= count;
            for (auto [k, count] : spans.asKeyValueRange())
                if (count)
                    items->addItem((count > 0 ? "+" : "") + QString::number(count) + "   " +
                                   k.section(':', -1));
            auto text = dims(proposed.area.size()) + "    ·    " +
                        QString::number(proposed.model.count - e.w.count) + " block change";
            if (method == ResizeMode::Repeat)
                text += QString("\n%1 full bays   ·   %2 spare columns")
                            .arg(proposed.bays)
                            .arg(proposed.leftover);
            if (!proposed.linkedRegions.empty())
                text += QString("\n%1 linked regions · %2 local exceptions kept")
                            .arg(proposed.linkedRegions.size())
                            .arg(proposed.preserved);
            if (detach->isChecked() && !proposed.links.empty())
                text += "\nReview links to detach below.";
            auto check = [&](Box area) {
                return checkBuild(proposed.model, area, false, CheckScope::Contextual,
                                  [&](Pos p) { return siteBlock(proposed.model, e.v->survey.get(), p); })
                    .count;
            };
            auto findings = proposed.linkedRegions.empty() ? check(proposed.area) : 0;
            for (auto region : proposed.linkedRegions)
                findings += check(region);
            if (findings)
                text += "\nReview " + QString::number(findings) + " build findings";
            info->setText(text);
            view->area = proposed.area;
            view->regions = proposed.linkedRegions;
            view->axis = a;
            view->low = roof ? 0 : start->value();
            view->high = roof ? 0 : end->value();
            proposed.model.selection = proposed.area;
            if (!proposed.linkedRegions.empty()) {
                Box all;
                for (auto region : proposed.linkedRegions) {
                    all.add(region.lo);
                    all.add(region.hi);
                }
                proposed.model.selection = all;
            }
            view->syncSurvey();
            view->rebuild = true;
            if (!view->heldEnd)
                view->fit(false);
            view->update();
            approve->setEnabled(length->value() != original.size()[a] || detach->isChecked());
        } catch (const std::exception &ex) {
            info->setText(ex.what());
        }
    };
    auto setup = [&](int a) {
        QScopedValueRollback guard(setting, true);
        auto n = original.size()[a];
        int edge = partial && a != 1 ? (n - 1) / 2 : n > 2 ? 1 : 0;
        start->setValue(edge);
        end->setValue(edge);
        bay->setValue(std::min(3, n - 2 * edge));
        length->setValue(n);
        if (int i = sourcePart(e.w, original); i >= 0) {
            auto saved = e.w.extensions.value(dimensionsKey).at(e.w.parts[i].uid);
            if (saved.type && saved.value("Axis") == a) {
                start->setValue(saved.value("Start"));
                end->setValue(saved.value("End"));
                bay->setValue(saved.value("Bay"));
                mode->setCurrentIndex(std::clamp(saved.value("Mode"), 0, 2));
            }
        }
    };
    view->resizeTo = [&](int value) { length->setValue(value); };
    view->markRegion = [&](int first, int last) {
        int n = original.size()[axis->currentIndex()];
        if (length->value() != n || mode->currentIndex() == 2)
            return;
        setting = true;
        start->setValue(std::min(first, last));
        end->setValue(n - 1 - std::max(first, last));
        bay->setValue(std::abs(last - first) + 1);
        setting = false;
        refresh();
    };
    for (auto n : {start, end, bay, length})
        QObject::connect(n, &QSpinBox::valueChanged, &d, refresh);
    QObject::connect(detach, &QCheckBox::toggled, &d, refresh);
    QObject::connect(center, &QCheckBox::toggled, &d, refresh);
    QObject::connect(axis, &QComboBox::currentIndexChanged, &d, [&](int a) {
        if (!setting) {
            setup(a);
            refresh();
        }
    });
    QObject::connect(mode, &QComboBox::currentIndexChanged, &d, [&](int m) {
        if (setting)
            return;
        if (m == 2 && axis->currentIndex() != 1) {
            setting = true;
            axis->setCurrentIndex(1);
            setup(1);
            mode->setCurrentIndex(2);
            setting = false;
        }
        refresh();
    });
    int active = original.size().x >= original.size().z ? 0 : 2;
    if (partial && localSpan[active] != original.size()[active])
        active = 2 - active;
    if (int i = sourcePart(e.w, original); i >= 0)
        active =
            std::clamp(e.w.extensions.value(dimensionsKey).at(e.w.parts[i].uid).value("Axis", active), 0, 2);
    axis->setCurrentIndex(active);
    setup(active);
    refresh();
    if (d.exec() && approve->isEnabled()) {
        e.apply("Resize architecture", [&] {
            e.w.active->transferred = original;
            adoptGeometry(e.w, proposed.model);
            e.w.selection = proposed.area;
        });
        e.v->fit(false);
    }
}
