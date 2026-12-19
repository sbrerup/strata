#include "layers.h"
#include "editor.h"

namespace {
constexpr int gridLimit = 512, imageLimit = 4096;
constexpr int left = 72, right = 42, top = 52, bottom = 32;
const QColor background("#15191f"), ink("#ecf1f5"), muted("#b1bdcd"), accent("#6de5c1");
const QColor underlay("#485363");
const QString tooLarge = "Use a smaller selection. The map supports up to 512 × 512 cells.";

bool fits(Box b) {
    return b.valid() && b.size().x <= gridLimit && b.size().z <= gridLimit;
}

QString code(int index) {
    QString text;
    do {
        text.prepend(QChar('A' + index % 26));
        index = index / 26 - 1;
    } while (index >= 0);
    return text;
}

QColor color(int index) {
    static const QColor colors[] = {"#87d9bf", "#ccac8f", "#acc7ed", "#ffd881", "#dc9aab", "#a9ce80",
                                    "#ac9ce6", "#7acbdc", "#e79a6f", "#c5d0da", "#d9adcf", "#a5bbb2"};
    auto group = index / std::size(colors);
    auto chip = colors[index % std::size(colors)];
    if (group)
        chip =
            QColor::fromHsv((chip.hsvHue() + group * 7) % 360, 65 + (group % 3) * 35, 170 + (group % 4) * 22);
    return chip;
}

QString blockLabel(Id id) {
    auto state = layerState(id);
    state.replace(",", ", ");
    return state.startsWith("minecraft:") ? state.mid(10) : state;
}
QString number(qint64 n) {
    return QLocale(QLocale::English).toString(n);
}
QString blockCount(qint64 n) {
    return number(n) + (n == 1 ? " block" : " blocks");
}
QFont font(int size, bool bold = false) {
    auto f = QApplication::font();
    f.setPixelSize(size);
    f.setBold(bold);
    return f;
}

QSize mapSize(const LayerSheet &s, int step) {
    return {s.area.size().x * step + left + right, s.area.size().z * step + top + bottom};
}

void paintMap(QPainter &p, const LayerSheet &s, const LayerIndex &index, int step, Id focus = 0) {
    const auto lo = s.area.lo, size = s.area.size();
    const int width = size.x * step, height = size.z * step;
    p.fillRect(left, top, width, height, QColor("#232a33"));
    p.setFont(font(12, true));
    p.setPen(accent);
    p.drawText(QRect(0, 0, mapSize(s, step).width(), 20), Qt::AlignCenter, "North ↑     X →");
    p.drawText(QRect(0, top - 24, left - 12, 20), Qt::AlignCenter, "Z ↓");

    auto interval = [](int space, int step) {
        for (int n : {1, 2, 5, 10, 20, 50, 100})
            if (n * step >= space)
                return n;
        return 200;
    };
    p.setFont(font(step < 14 ? 9 : 11));
    const auto digits = std::max(QString::number(lo.x).size(), QString::number(s.area.hi.x).size());
    const int everyX = interval(7 * digits + 5, step), everyZ = interval(15, step);
    const auto clip = p.clipBoundingRect();
    for (int z = 0; z < size.z; ++z) {
        int y = top + z * step;
        if (p.hasClipping() && (y + step < clip.top() || y > clip.bottom()))
            continue;
        for (int x = 0; x < size.x; ++x) {
            int u = left + x * step;
            if (p.hasClipping() && (u + step < clip.left() || u > clip.right()))
                continue;
            int i = z * size.x + x;
            Id id = s.cells[i];
            if (!id) {
                if (!s.below.empty() && s.below[i])
                    p.fillRect(u, y, step, step, underlay);
                continue;
            }
            int k = index.symbols.value(id);
            QRect cell(u, y, step, step);
            bool dim = focus && focus != id;
            p.fillRect(cell, dim ? color(k).darker(290) : color(k));
            if (!dim && step >= 10) {
                const auto symbol = code(k);
                if (p.fontMetrics().horizontalAdvance(symbol) >= step)
                    continue;
                p.setPen(QColor("#16222b"));
                p.drawText(cell, Qt::AlignCenter, symbol);
            }
        }
    }
    p.setFont(font(11));
    for (int axis : {0, 2})
        for (int i = 0; i <= size[axis]; ++i) {
            int v = lo[axis] + i, a = i * step;
            if (step >= 5 || v % 5 == 0) {
                p.setPen(QColor(7, 11, 16, v % 5 == 0 ? 145 : 60));
                if (axis == 0)
                    p.drawLine(left + a, top, left + a, top + height);
                else
                    p.drawLine(left, top + a, left + width, top + a);
            }
            int interval = axis == 0 ? everyX : everyZ;
            if (i == size[axis] || (size[axis] <= interval ? i != 0 : v % interval != 0))
                continue;
            p.setPen(muted);
            if (axis == 0)
                p.drawText(QRect(left + a + step / 2 - 36, top - 24, 72, 20), Qt::AlignCenter,
                           QString::number(v));
            else
                p.drawText(QRect(0, top + a + step / 2 - 9, left - 9, 18), Qt::AlignVCenter | Qt::AlignRight,
                           QString::number(v));
        }
}
} // namespace

QString layerState(Id id) {
    return state(nameOf(id), stateDefaults(id));
}

LayerIndex indexLayers(const World &w, Box area) {
    QSet<int> levels;
    LayerIndex index;
    QHash<QString, Id> representatives;
    QHash<Id, QString> names;
    QHash<Id, qint64> seen;
    w.visit(area, [&](Pos p, Id id) {
        levels.insert(p.y);
        if (levels.size() > 8192)
            fail("Choose a region with at most 8,192 occupied levels.");
        auto it = index.equivalent.constFind(id);
        if (it == index.equivalent.cend()) {
            auto full = layerState(id);
            Id key = representatives.value(full, id);
            representatives.insert(full, key);
            names.insert(key, full);
            index.equivalent.insert(id, key);
            ++seen[key];
        } else
            ++seen[it.value()];
    });
    index.levels = levels.values();
    std::sort(index.levels.begin(), index.levels.end());
    // Frequent materials get the shortest symbols. Keep them stable when flipping pages.
    auto types = seen.keys();
    std::sort(types.begin(), types.end(), [&](Id a, Id b) {
        return seen.value(a) == seen.value(b) ? names.value(a) < names.value(b)
                                              : seen.value(a) > seen.value(b);
    });
    for (int i = 0; i < types.size(); ++i)
        index.symbols[types.at(i)] = i;
    return index;
}

Id LayerSheet::at(int x, int z) const {
    if (cells.empty() || !area.has({x, area.lo.y, z}))
        return 0;
    return cells[(z - area.lo.z) * area.size().x + x - area.lo.x];
}
Id LayerSheet::belowAt(int x, int z) const {
    if (below.empty() || !area.has({x, area.lo.y, z}))
        return 0;
    return below[(z - area.lo.z) * area.size().x + x - area.lo.x];
}
void LayerSheet::showBelow(const World &w, bool visible) {
    below.clear();
    if (!visible || cells.empty())
        return;
    // The reference is always exactly one block down, even across gaps between occupied floors.
    auto b = area;
    b.lo.y = b.hi.y = area.lo.y - 1;
    below.fill(0, cells.size());
    w.visit(b, [&](Pos p, Id id) {
        int i = (p.z - b.lo.z) * b.size().x + p.x - b.lo.x;
        if (!cells[i])
            below[i] = id;
    });
}

LayerSheet readLayer(const World &w, Box area, int y, const LayerIndex &index) {
    LayerSheet s;
    if (!area.valid() || y < area.lo.y || y > area.hi.y)
        return s;
    area.lo.y = area.hi.y = y;
    s.area = area;
    s.cropped = !fits(area);
    Box footprint;
    w.visit(area, [&](Pos p, Id id) {
        footprint.add(p);
        s.quantities[index.equivalent.value(id, id)]++;
        s.count++;
    });
    if (!s.count)
        return s;
    if (s.cropped)
        s.area = footprint;
    s.types = s.quantities.keys();
    std::sort(s.types.begin(), s.types.end(),
              [&](Id a, Id b) { return index.symbols.value(a) < index.symbols.value(b); });
    if (fits(s.area)) {
        auto size = s.area.size();
        s.cells.resize(size.x * size.z);
        w.visit(s.area, [&](Pos p, Id id) {
            auto q = p - s.area.lo;
            s.cells[q.z * size.x + q.x] = index.equivalent.value(id, id);
        });
    }
    return s;
}

QImage layerImage(const LayerSheet &s, const LayerIndex &index, QString title) {
    if (s.cells.empty())
        fail(tooLarge);
    constexpr int keyWidth = 415;
    const int header = s.below.empty() ? 86 : 105;
    constexpr int wrap = Qt::TextWordWrap | Qt::TextWrapAnywhere;
    auto size = s.area.size();
    int step = std::min(
        {30, (imageLimit - left - right - keyWidth) / size.x, (imageLimit - top - bottom - header) / size.z});
    QFontMetrics labels(font(11));
    if (step < 14 ||
        std::any_of(
            s.types.cbegin(), s.types.cend(),
            [&](Id id) { return labels.horizontalAdvance(code(index.symbols.value(id))) >= step; }))
        fail("The full layer would make the cell labels unreadable. Select a smaller area to save a PNG.");
    auto map = mapSize(s, step);
    int keyX = std::max(map.width(), 310);
    QList<QRect> rows;
    QFontMetrics metrics(font(13));
    int rowY = header + 30;
    for (Id id : s.types) {
        int h = metrics.boundingRect(QRect(0, 0, keyWidth - 132, imageLimit), wrap, blockLabel(id)).height();
        rows << QRect(keyX + 52, rowY, keyWidth - 132, std::max(30, h + 8));
        rowY += rows.last().height();
        if (rowY + 16 > imageLimit)
            fail("The key exceeds the PNG height. Select a region with fewer block states.");
    }
    QImage out(keyX + keyWidth, std::max(header + map.height(), rowY + 16), QImage::Format_RGB32);
    if (out.isNull())
        fail("Not enough memory to create the layer image.");
    out.fill(background);
    QPainter p(&out);
    p.setFont(font(21, true));
    p.setPen(ink);
    QString heading = QString("Y = %1    ·    ").arg(s.area.lo.y) + title;
    p.drawText(24, 33, p.fontMetrics().elidedText(heading, Qt::ElideRight, out.width() - 48));
    p.setFont(font(14));
    p.setPen(muted);
    p.drawText(24, 60,
               QString("X  %1 to %2     ·     Z  %3 to %4     ·     %5")
                   .arg(s.area.lo.x)
                   .arg(s.area.hi.x)
                   .arg(s.area.lo.z)
                   .arg(s.area.hi.z)
                   .arg(blockCount(s.count)));
    if (!s.below.empty()) {
        p.fillRect(24, 74, 13, 13, underlay);
        p.drawText(
            46, 86,
            QString("Reference only    ·    Y = %1    ·    Excluded from counts").arg(s.area.lo.y - 1));
    }
    p.save();
    p.translate((keyX - map.width()) / 2, header);
    paintMap(p, s, index, step);
    p.restore();
    p.setFont(font(13, true));
    p.setPen(accent);
    p.drawText(keyX, header + 16, "Block state");
    p.drawText(keyX + keyWidth - 63, header + 16, "Count");
    for (int i = 0; i < rows.size(); ++i) {
        auto id = s.types.at(i);
        auto symbol = index.symbols.value(id);
        const auto row = rows.at(i);
        QRect chip(keyX, row.center().y() - 11, 44, 23);
        p.fillRect(chip, color(symbol));
        p.setPen(background);
        p.setFont(font(12, true));
        p.drawText(chip, Qt::AlignCenter, code(symbol));
        p.setFont(font(13));
        p.setPen(ink);
        p.drawText(row, wrap | Qt::AlignVCenter, blockLabel(id));
        p.drawText(QRect(row.right() + 4, row.top(), 54, row.height()), Qt::AlignRight | Qt::AlignVCenter,
                   number(s.quantities.value(id)));
    }
    return out;
}

namespace {
class LayerMap : public QWidget {
  public:
    LayerIndex index;
    LayerSheet sheet;
    QString message;
    Id focus = 0;
    int zoom = 0;
    std::function<void(Id)> picked;

    LayerMap() {
        setObjectName("layerMap");
        setMouseTracking(true);
    }
    int step() const {
        if (zoom || sheet.cells.empty())
            return std::max(zoom, 1);
        auto size = sheet.area.size();
        return std::clamp(std::min((width() - left - right) / size.x, (height() - top - bottom) / size.z), 1,
                          48);
    }
    void scale(int value) {
        zoom = value;
        setMinimumSize(sheet.cells.empty() ? QSize(1, 1) : mapSize(sheet, std::max(zoom, 1)));
        update();
    }
    QPoint origin() const {
        QSize margin = size() - mapSize(sheet, step());
        return {std::max(0, margin.width() / 2), std::max(0, margin.height() / 2)};
    }
    void paintEvent(QPaintEvent *event) override {
        QPainter p(this);
        p.fillRect(rect(), background);
        if (!message.isEmpty()) {
            p.setPen(muted);
            p.drawText(rect().adjusted(20, 20, -20, -20), Qt::AlignCenter | Qt::TextWordWrap, message);
            return;
        }
        p.setClipRect(event->rect());
        p.translate(origin());
        paintMap(p, sheet, index, step(), focus);
    }
    Pos cellAt(QPoint screen) const {
        auto q = screen - origin() - QPoint(left, top);
        if (q.x() < 0 || q.y() < 0)
            return Pos(-30000001);
        return sheet.area.lo + Pos(q.x() / step(), 0, q.y() / step());
    }
    void mouseMoveEvent(QMouseEvent *e) override {
        auto pos = cellAt(e->pos());
        if (auto id = sheet.at(pos.x, pos.z)) {
            setCursor(Qt::PointingHandCursor);
            QToolTip::showText(e->globalPosition().toPoint(), coords(pos, ", ") + "\n" + layerState(id),
                               this);
        } else if (auto id = sheet.belowAt(pos.x, pos.z)) {
            unsetCursor();
            pos.y--;
            QToolTip::showText(e->globalPosition().toPoint(),
                               "Below  ·  " + coords(pos, ", ") + "\n" + layerState(id), this);
        } else {
            unsetCursor();
            QToolTip::hideText();
        }
    }
    void mousePressEvent(QMouseEvent *e) override {
        auto pos = cellAt(e->pos());
        picked(sheet.at(pos.x, pos.z));
    }
};

QPushButton *action(QString name, QString text) {
    auto b = new QPushButton(text);
    b->setObjectName(name);
    b->setAutoDefault(false);
    b->setCursor(Qt::PointingHandCursor);
    return b;
}
} // namespace

void showLayerPlan(Editor &e) {
    QDialog d(&e);
    d.setObjectName("layerDialog");
    d.setWindowTitle("Layer guide");
    d.resize(QSize(980, 670).boundedTo(e.size() - QSize(32, 60)));
    auto layout = new QVBoxLayout(&d);
    layout->setContentsMargins(16, 16, 16, 16);
    layout->setSpacing(12);
    auto topRow = new QHBoxLayout;
    layout->addLayout(topRow);
    auto scope = new QComboBox;
    scope->setObjectName("layerScope");
    if (e.w.selection)
        scope->addItem("Selection");
    scope->addItem("Whole project");
    auto prev = action("layerPrev", "‹  Previous");
    auto next = action("layerNext", "Next  ›");
    auto levels = new QComboBox;
    levels->setObjectName("layerChoice");
    levels->setMinimumWidth(115);
    auto count = new QLabel;
    count->setObjectName("heading");
    topRow->addWidget(scope);
    topRow->addWidget(prev);
    topRow->addWidget(levels);
    topRow->addWidget(next);
    topRow->addStretch();
    topRow->addWidget(count);

    auto body = new QHBoxLayout;
    layout->addLayout(body, 1);
    auto scroll = new QScrollArea;
    auto map = new LayerMap;
    scroll->setFrameShape(QFrame::NoFrame);
    scroll->setStyleSheet(
        "QScrollBar:horizontal{background:#15191f;height:9px;}"
        "QScrollBar::handle:horizontal{background:#464c56;min-width:35px;border-radius:4px;}"
        "QScrollBar::add-line:horizontal,QScrollBar::sub-line:horizontal{width:0;}"
        "QScrollBar::add-page:horizontal,QScrollBar::sub-page:horizontal{background:none;}");
    scroll->setWidgetResizable(true);
    scroll->setWidget(map);
    scroll->setMinimumSize(300, 220);
    body->addWidget(scroll, 1);
    auto key = new QTableWidget(0, 3);
    key->setObjectName("layerKey");
    key->setHorizontalHeaderLabels({"Key", "Block state", "Count"});
    key->setFixedWidth(310);
    key->horizontalHeader()->setSectionResizeMode(QHeaderView::ResizeToContents);
    key->horizontalHeader()->setSectionResizeMode(1, QHeaderView::Stretch);
    key->verticalHeader()->hide();
    key->verticalHeader()->setDefaultSectionSize(34);
    key->setShowGrid(false);
    key->setIconSize(QSize(26, 26));
    key->setSelectionBehavior(QAbstractItemView::SelectRows);
    key->setSelectionMode(QAbstractItemView::SingleSelection);
    key->setEditTriggers(QAbstractItemView::NoEditTriggers);
    body->addWidget(key);

    auto note = new QLabel;
    note->setObjectName("tiny");
    note->setWordWrap(true);
    note->setTextFormat(Qt::PlainText);
    layout->addWidget(note);
    auto footer = new QHBoxLayout;
    layout->addLayout(footer);
    auto minus = action("layerSmaller", "−");
    auto plus = action("layerLarger", "+");
    auto fit = action("layerFit", "Fit");
    auto below = new QCheckBox("Show layer below");
    below->setObjectName("layerBelow");
    below->setToolTip(
        "Show blocks one level below in gray on the map and PNG. Counts cover only this level.");
    auto save = action("layerSave", "Save PNG…");
    auto jump = action("layerJump", "Open in top view");
    jump->setIcon(icon("layers", "#102d27"));
    jump->setStyleSheet("QPushButton{background:#65e4bc;color:#102d27;font-weight:700;padding:7px 14px;}"
                        "QPushButton:hover{background:#84eeca;} QPushButton:disabled{background:#414752;}");
    auto close = action("layerClose", "Close");
    footer->addWidget(minus);
    footer->addWidget(fit);
    footer->addWidget(plus);
    footer->addSpacing(10);
    footer->addWidget(below);
    footer->addStretch();
    footer->addWidget(close);
    footer->addWidget(save);
    footer->addWidget(jump);

    Box area;
    auto y = [&] { return levels->currentData().toInt(); };
    auto caption = [&] {
        const auto &s = map->sheet;
        if (!map->message.isEmpty()) {
            note->setText(map->message);
            return;
        }
        auto bounds = QString("X  %1 to %2    ·    Z  %3 to %4   ")
                          .arg(s.area.lo.x)
                          .arg(s.area.hi.x)
                          .arg(s.area.lo.z)
                          .arg(s.area.hi.z);
        if (s.types.size() > key->rowCount())
            note->setText(bounds + "Showing the first 512 states. Select a smaller area for the full key.");
        else if (map->focus)
            note->setText(bounds + layerState(map->focus) + "    ·    Click an empty cell to clear.");
        else
            note->setText(
                bounds + (s.cropped ? "Layer bounds only. " : "") +
                "Click a cell or key to highlight its state. Hover for coordinates. Zoom in for labels.");
    };
    auto show = [&] {
        int i = levels->currentIndex();
        prev->setEnabled(i > 0);
        next->setEnabled(i >= 0 && i + 1 < levels->count());
        auto &s = map->sheet;
        s = i < 0 ? LayerSheet{} : readLayer(e.w, area, y(), map->index);
        below->setEnabled(!s.cells.empty());
        s.showBelow(e.w, below->isChecked());
        if (i >= 0)
            map->message = s.cells.empty() ? tooLarge : QString();
        count->setText(
            i < 0 ? QString()
                  : QString("%1 of %2    ·    %3").arg(i + 1).arg(levels->count()).arg(blockCount(s.count)));
        map->focus = 0;
        map->scale(s.cells.empty() ? 0 : map->zoom);
        QSignalBlocker blockSignals(key);
        key->clearContents();
        key->setRowCount(std::min<qsizetype>(512, s.types.size()));
        for (int row = 0; row < key->rowCount(); ++row) {
            auto id = s.types.at(row);
            int k = map->index.symbols.value(id);
            auto chip = new QTableWidgetItem(code(k));
            chip->setTextAlignment(Qt::AlignCenter);
            chip->setBackground(color(k));
            chip->setForeground(background);
            key->setItem(row, 0, chip);
            auto state = new QTableWidgetItem(row < 128 ? e.assets.icon(id) : QPixmap{}, blockLabel(id));
            state->setToolTip(layerState(id));
            key->setItem(row, 1, state);
            auto n = new QTableWidgetItem(number(s.quantities.value(id)));
            n->setTextAlignment(Qt::AlignCenter);
            key->setItem(row, 2, n);
        }
        for (auto *b : {save, fit, plus, minus})
            b->setEnabled(!s.cells.empty());
        jump->setEnabled(i >= 0);
        caption();
    };
    auto refresh = [&] {
        int wanted = levels->currentIndex() >= 0 ? y() : e.v->planeOrigin.y;
        area = scope->currentIndex() == 0 && e.w.selection ? *e.w.selection : e.w.bounds();
        QSignalBlocker blockSignals(levels);
        levels->clear();
        map->index = {};
        map->zoom = 0;
        map->message = "No blocks in this area";
        try {
            map->index = indexLayers(e.w, area);
            for (int level : map->index.levels)
                levels->addItem("Y = " + QString::number(level), level);
            int idx = levels->findData(wanted);
            if (idx >= 0)
                levels->setCurrentIndex(idx);
        } catch (const std::exception &ex) {
            map->message = ex.what();
        }
        show();
    };
    map->picked = [&](Id id) {
        int row = map->sheet.types.indexOf(id);
        if (id && id != map->focus && row >= 0 && row < key->rowCount())
            key->setCurrentCell(row, 0);
        else
            key->setCurrentCell(-1, -1);
    };
    QObject::connect(key, &QTableWidget::currentCellChanged, &d, [&](int row) {
        map->focus = row < 0 ? 0 : map->sheet.types.value(row);
        map->update();
        caption();
    });
    QObject::connect(scope, &QComboBox::currentIndexChanged, &d, refresh);
    QObject::connect(below, &QCheckBox::toggled, &d, [&](bool on) {
        map->sheet.showBelow(e.w, on);
        map->update();
    });
    QObject::connect(levels, &QComboBox::currentIndexChanged, &d, show);
    QObject::connect(prev, &QPushButton::clicked, &d,
                     [&] { levels->setCurrentIndex(levels->currentIndex() - 1); });
    QObject::connect(next, &QPushButton::clicked, &d,
                     [&] { levels->setCurrentIndex(levels->currentIndex() + 1); });
    QObject::connect(minus, &QPushButton::clicked, &d, [&] { map->scale(std::max(1, map->step() * 2 / 3)); });
    QObject::connect(plus, &QPushButton::clicked, &d,
                     [&] { map->scale(std::clamp(map->step() * 3 / 2, 2, 48)); });
    QObject::connect(fit, &QPushButton::clicked, &d, [&] { map->scale(0); });
    QObject::connect(close, &QPushButton::clicked, &d, &QDialog::reject);
    QObject::connect(jump, &QPushButton::clicked, &d, [&] {
        d.accept();
        e.v->setPlane(1, true);
        e.v->layer(y(), true);
        auto selection = e.w.selection;
        e.w.selection = map->sheet.area;
        e.v->fit(false);
        e.w.selection = selection;
    });
    QObject::connect(save, &QPushButton::clicked, &d, [&] {
        try {
            auto image = layerImage(map->sheet, map->index, e.w.title);
            QFileDialog dialog(&d, "Save layer guide", QString("layer-Y%1.png").arg(y()),
                               "PNG image (*.png)");
            dialog.setAcceptMode(QFileDialog::AcceptSave);
            dialog.setDefaultSuffix("png");
            if (!dialog.exec())
                return;
            auto path = dialog.selectedFiles().first();
            QSaveFile file(path);
            if (!file.open(QIODevice::WriteOnly) || !image.save(&file, "PNG") || !file.commit())
                fail("Could not save PNG. " + file.errorString());
            note->setText("Saved " + QFileInfo(path).fileName());
        } catch (const std::exception &ex) {
            QMessageBox::warning(&d, "Layer guide", ex.what());
        }
    });
    refresh();
    d.exec();
}
