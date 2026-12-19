#include "editor.h"
namespace {
const QColor accent("#73efca"), muted("#adb9c8");
}
Tiles::Tiles(Assets &assets, bool bar) : a(assets), hot(bar) {
    setFrameShape(QFrame::NoFrame);
    setMouseTracking(true);
    setCursor(Qt::PointingHandCursor);
    setFocusPolicy(Qt::TabFocus);
    setAccessibleName(hot ? "Hotbar" : "Block results");
    setAccessibleDescription("Arrow keys to browse. Enter to equip. F to toggle a favorite.");
    setHorizontalScrollBarPolicy(Qt::ScrollBarAlwaysOff);
    setVerticalScrollBarPolicy(hot ? Qt::ScrollBarAlwaysOff : Qt::ScrollBarAlwaysOn);
    viewport()->setAutoFillBackground(false);
    connect(verticalScrollBar(), &QScrollBar::valueChanged, this, [this] {
        if (hover >= 0 && inspected)
            inspected(0);
        hover = -1;
        viewport()->update();
    });
}
int Tiles::index(QPoint p) const {
    int s = cell();
    if (!s || !viewport()->rect().contains(p) || p.x() >= s * (hot ? 9 : 5))
        return -1;
    int idx = p.x() / s + ((p.y() + verticalScrollBar()->value()) / s) * (hot ? 9 : 5);
    return idx < items.size() ? idx : -1;
}
int Tiles::itemFor(Id id, bool exact) const {
    int i = items.indexOf(id);
    if (i >= 0 || exact)
        return i;
    const auto key = base(nameOf(id));
    auto it = std::ranges::find_if(items, [&](Id value) { return nameOf(value) == key; });
    return it == items.cend() ? -1 : it - items.cbegin();
}
void Tiles::match(QString query) {
    query = query.simplified().toLower().replace(' ', '_');
    if (query.startsWith("minecraft:"))
        query.remove(0, 10);
    if (query.isEmpty())
        return;
    // Keep the familiar catalog order within each rank. Exact IDs win,
    // then prefixes and phrases, then independent terms in any order.
    auto terms = query.split('_', Qt::SkipEmptyParts);
    QList<Id> ranked[5];
    for (Id id : std::as_const(items)) {
        const auto &name = nameOf(id);
        auto full = name.startsWith("minecraft:") ? name.mid(10) : name;
        const auto path = base(full).section(':', -1);
        if (path == query || full == query)
            ranked[0] << id;
        else if (path.startsWith(query))
            ranked[1] << id;
        else if (full.contains(query))
            ranked[2] << id;
        else if (terms.size() > 1 &&
                 std::ranges::all_of(terms, [&](const QString &term) { return full.contains(term); }))
            ranked[path.count('_') + 1 == terms.size() ? 3 : 4] << id;
    }
    items = ranked[0] + ranked[1] + ranked[2] + ranked[3] + ranked[4];
}
void Tiles::highlightItem(int i) {
    if (items.isEmpty()) {
        highlight = -1;
        if (inspected)
            inspected(0);
        return;
    }
    highlight = std::clamp(i, 0, int(items.size()) - 1);
    int y = highlight / (hot ? 9 : 5) * cell();
    auto bar = verticalScrollBar();
    if (y < bar->value())
        bar->setValue(y);
    else if (y + cell() > bar->value() + viewport()->height())
        bar->setValue(y + cell() - viewport()->height());
    setAccessibleName((hot ? "Hotbar   " : "Block   ") + pretty(items[highlight]));
    if (inspected)
        inspected(items[highlight]);
    viewport()->update();
}
void Tiles::focusInEvent(QFocusEvent *e) {
    QAbstractScrollArea::focusInEvent(e);
    highlightItem(std::max(current, 0));
}
void Tiles::focusOutEvent(QFocusEvent *e) {
    QAbstractScrollArea::focusOutEvent(e);
    highlight = -1;
    if (inspected)
        inspected(0);
    viewport()->update();
}
void Tiles::keyPressEvent(QKeyEvent *e) {
    if (items.isEmpty() || e->modifiers() != Qt::NoModifier)
        return QAbstractScrollArea::keyPressEvent(e);
    int cols = hot ? 9 : 5;
    int page = cols * std::max(1, viewport()->height() / std::max(1, cell()));
    switch (e->key()) {
    case Qt::Key_Home:
        return highlightItem(0);
    case Qt::Key_End:
        return highlightItem(items.size() - 1);
    case Qt::Key_Left:
        return highlightItem(highlight - 1);
    case Qt::Key_Right:
        return highlightItem(highlight + 1);
    case Qt::Key_Up:
        if (highlight < cols && returnToSearch)
            return returnToSearch();
        return highlightItem(highlight - cols);
    case Qt::Key_Down:
        return highlightItem(highlight + cols);
    case Qt::Key_PageUp:
        return highlightItem(highlight - page);
    case Qt::Key_PageDown:
        return highlightItem(highlight + page);
    case Qt::Key_F:
    case Qt::Key_Return:
    case Qt::Key_Enter:
    case Qt::Key_Space:
        if (!e->isAutoRepeat() && highlight >= 0 && highlight < items.size()) {
            bool favorite = e->key() == Qt::Key_F;
            choose(highlight, favorite);
            if (!favorite && activated)
                activated();
        }
        return;
    default:
        QAbstractScrollArea::keyPressEvent(e);
    }
}
void Tiles::refresh() {
    int rows = (items.size() + 4) / 5;
    verticalScrollBar()->setRange(0, hot ? 0 : std::max(0, rows * cell() - viewport()->height()));
    verticalScrollBar()->setPageStep(viewport()->height());
    verticalScrollBar()->setSingleStep(std::max(1, cell() / 2));
    if (hover >= 0 && inspected)
        inspected(0);
    hover = -1;
    if (hasFocus())
        highlightItem(highlight);
    viewport()->update();
}
void Tiles::paintEvent(QPaintEvent *) {
    QPainter p(viewport());
    p.setRenderHint(QPainter::Antialiasing);
    p.setRenderHint(QPainter::SmoothPixmapTransform);
    if (!hot)
        p.fillRect(viewport()->rect(), QColor("#1b1e24"));
    else {
        p.setPen(QPen(QColor(132, 155, 175, 125), 1));
        p.setBrush(QColor(16, 21, 28, 230));
        p.drawRoundedRect(viewport()->rect().adjusted(0, 0, -1, -1), 10, 10);
    }
    if (items.empty()) {
        p.setPen(muted);
        p.drawText(viewport()->rect().adjusted(8, 0, -8, 0), Qt::AlignCenter | Qt::TextWordWrap,
                   emptyHint.isEmpty() ? "No blocks found" : emptyHint);
        return;
    }
    int s = cell();
    if (!s)
        return;
    int offset = verticalScrollBar()->value(), cols = hot ? 9 : 5;
    for (int i = offset / s * cols; i < items.size(); i++) {
        QRect rect(i % cols * s, i / cols * s - offset, s, s);
        if (rect.top() >= viewport()->height())
            break;
        rect.adjust(2, 2, -2, -2);
        p.setPen(i == highlight ? QPen(QColor("#c1ddff"), 2)
                 : i == current ? QPen(accent, 1.8)
                                : QPen(QColor(i == hover ? "#95a4b9" : "#393f49")));
        p.setBrush(QColor(i == current ? "#25473f" : i == hover ? "#3b414b" : "#272b32"));
        p.drawRoundedRect(rect.adjusted(1, 1, -1, -1), 6, 6);
        int sz = rect.width() - (hot ? 13 : 9);
        QRect img(0, 0, sz, sz);
        img.moveCenter(rect.center() + QPoint(1, hot ? 3 : 1));
        p.drawPixmap(img, a.icon(items[i]));
        if (favorites && favorites->contains(items[i])) {
            static const auto star = icon("star", "#ffda80");
            auto badge = QRect(rect.right() - 15, rect.top() + 1, 15, 15);
            p.setPen(Qt::NoPen);
            p.setBrush(QColor(22, 27, 35, 229));
            p.drawEllipse(badge);
            star.paint(&p, badge.adjusted(1, 1, -1, -1));
        }
        if (hot) {
            p.setPen(i == current ? accent : QColor("#bcc7d5"));
            auto font = p.font();
            font.setPixelSize(11);
            font.setBold(true);
            p.setFont(font);
            p.drawText(rect.adjusted(6, 1, 0, 0), Qt::AlignLeft | Qt::AlignTop, QString::number(i + 1));
            if (i == current) {
                p.setPen(Qt::NoPen);
                p.setBrush(accent);
                p.drawRoundedRect(rect.center().x() - 8, rect.bottom() - 3, 17, 3, 1.5, 1.5);
            }
        }
    }
}
void Tiles::mouseMoveEvent(QMouseEvent *e) {
    int i = index(e->pos());
    if (i != hover) {
        hover = i;
        if (inspected)
            inspected(items.value(i));
        viewport()->update();
    }
}
void Tiles::leaveEvent(QEvent *) {
    hover = -1;
    if (inspected)
        inspected(items.value(highlight));
    viewport()->update();
}
void Tiles::mousePressEvent(QMouseEvent *e) {
    int n = index(e->pos());
    if (n >= 0 && (e->button() == Qt::LeftButton || e->button() == Qt::RightButton))
        choose(n, e->button() == Qt::RightButton);
}
bool Tiles::viewportEvent(QEvent *e) {
    if (e->type() == QEvent::ToolTip) {
        auto h = static_cast<QHelpEvent *>(e);
        int i = index(h->pos());
        if (i >= 0) {
            auto id = items[i];
            QString details = (hot ? QString("Slot %1   ·   ").arg(i + 1) : QString()) + pretty(id);
            if (nameOf(id).contains('['))
                details += "\n" + nameOf(id).section('[', 1).chopped(1).replace(",", ", ");
            details += favorites && favorites->contains(id) ? "\nRight-click to remove from favorites"
                                                            : "\nRight-click to favorite";
            QToolTip::showText(h->globalPos(), details, this);
        } else
            QToolTip::hideText();
        return true;
    }
    return QAbstractScrollArea::viewportEvent(e);
}
