#include "view.h"

namespace {
QPointF project(const View &view, V3 p) {
    auto q = view.vp * glm::vec4(p, 1);
    return {(1 + q.x / q.w) * view.width() * .5, (1 - q.y / q.w) * view.height() * .5};
}

// The dark keyline keeps a one-pixel highlight legible on snow and emissive blocks.
void contour(QPainter &p, const QPainterPath &path, QColor color, float fill) {
    p.save();
    p.setBrush(Qt::NoBrush);
    if (fill) {
        auto tint = color;
        tint.setAlphaF(fill * color.alphaF());
        p.fillPath(path, tint);
    }
    p.setPen(QPen(QColor(5, 15, 23, color.alpha() * 2 / 3), 3.6, Qt::SolidLine, Qt::RoundCap, Qt::RoundJoin));
    p.drawPath(path);
    p.setPen(QPen(color, 1.65, Qt::SolidLine, Qt::RoundCap, Qt::RoundJoin));
    p.drawPath(path);
    p.restore();
}
} // namespace

void View::outlineFace(QPainter &p, BlockBox box, Pos normal, QColor color) {
    QPolygonF face;
    int axis = normal.x ? 0 : normal.y ? 1 : 2;
    for (int mask : {0, 1, 3, 2}) {
        auto point = box.lo;
        if (normal[axis] > 0)
            point[axis] = box.hi[axis];
        for (int i = 0; i < 2; ++i) {
            int a = (axis + i + 1) % 3;
            if (mask & (1 << i))
                point[a] = box.hi[a];
        }
        if (glm::dot(point - eye, forward) < .02f)
            return;
        face << project(*this, point);
    }
    QPainterPath path;
    path.addPolygon(face);
    path.closeSubpath();
    contour(p, path, color, .11f);
}

void View::outlineModel(QPainter &p, Pos cell, Id id, QColor color, float fill) {
    if (!id)
        return;
    // Outline only the silhouette. A full wire cube hides the orientation of a
    // stair, and outlining every quad makes fence posts look like wireframe.
    QPainterPath outline;
    outline.setFillRule(Qt::WindingFill);
    const auto &faces = assets.get(id).faces;
    if (faces.size() > 256)
        return; // A resource pack can supply arbitrarily intricate models.
    for (const auto &f : faces) {
        auto towardEye = ortho ? -forward : eye - (V3(cell) + f.p[0]);
        if (glm::dot(towardEye, f.normal) <= 0.f)
            continue;
        QPolygonF polygon;
        for (auto vertex : f.p) {
            auto point = vertex + V3(cell);
            if (glm::dot(point - eye, forward) < .02f)
                return;
            polygon << project(*this, point);
        }
        outline.addPolygon(polygon);
        outline.closeSubpath();
    }
    contour(p, outline.simplified(), color, fill);
}

void View::cursorLabel(QPainter &p, QString text, QColor color) {
    if (text.isEmpty() || width() < 90 || height() < 170)
        return;
    p.save();
    auto font = p.font();
    font.setPixelSize(12);
    font.setWeight(QFont::DemiBold);
    p.setFont(font);
    auto fm = p.fontMetrics();
    text = fm.elidedText(text, Qt::ElideRight, width() - 48);
    QRect badge(cursorPos + QPoint(19, 21), QSize(fm.horizontalAdvance(text) + 24, 29));
    if (singleBrush() && over && !dragging) {
        // Keep a close-up half/hinge label outside the target when possible.
        float left = cursorPos.x() - 19, right = cursorPos.x() + 19;
        for (int mask = 0; mask < 8; ++mask) {
            V3 q = V3(focus) + V3(mask & 1, (mask >> 1) & 1, (mask >> 2) & 1);
            if (glm::dot(q - eye, forward) <= .02f)
                continue;
            float x = project(*this, q).x();
            left = std::min(left, x - 10);
            right = std::max(right, x + 10);
        }
        if (right + badge.width() < width() - 10 && right < cursorPos.x() + 170)
            badge.moveLeft(qRound(right));
        else if (left > badge.width() + 10 && left > cursorPos.x() - 170)
            badge.moveRight(qRound(left));
    }
    if (badge.right() > width() - 10)
        badge.moveRight(cursorPos.x() - 18);
    badge.moveLeft(std::max(badge.x(), 10));
    auto bottom = height() - std::clamp(height() / 12, 42, 66) - 31;
    if (badge.bottom() > bottom)
        badge.moveBottom(std::min(cursorPos.y() - 18, bottom));
    if (badge.top() < 72)
        badge.moveTop(72);
    p.setPen(QColor(90, 105, 121, 190));
    p.setBrush(QColor(15, 22, 30, 240));
    p.drawRoundedRect(badge, 7, 7);
    p.setPen(color);
    p.drawText(badge, Qt::AlignCenter, text);
    p.restore();
}

void View::confirmPlacement(Box cells, bool erase) {
    if (!isVisible() || !isValid())
        return;
    confirmed = cells;
    confirmedAt = cursorPos;
    if (!singleBrush())
        lastStamp.clear();
    removed = erase;
    if (reduceMotion)
        return;
    confirmation.start();
    fade.start();
}

float View::previewStrength() const {
    // At rest the next block can cover the one just placed. Keep that
    // preview light until the user moves or changes material or mode.
    if (!singleBrush() || confirmedAt.x() < 0 || (cursorPos - confirmedAt).manhattanLength() > 3)
        return 1.f;
    float strength =
        tool == Tool::Build && !removed && !erasing && hit.found && lastStamp.contains(hit.p) ? .36f : 1.f;
    if (!confirmation.isValid())
        return strength;
    float t = std::clamp(confirmation.elapsed() / 155.f, 0.f, 1.f);
    return .14f + (strength - .14f) * t * t * (3.f - 2.f * t);
}
