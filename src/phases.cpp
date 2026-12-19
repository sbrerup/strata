#include "phases.h"
#include "editor.h"
#include "metadata.h"
#include "revisions.h"
#include "layers.h"
#include "details.h"
#include <QPdfWriter>

namespace {
const QString extension = "ConstructionPhases";
QString number(qint64 n) {
    return QLocale(QLocale::English).toString(n);
}

QString revisionSource(const World &w) {
    auto revision = approvedRevision(w);
    if (!revision.isEmpty()) {
        if (auto approved = approvedDesign(w)) {
            const auto diff = compareDesigns(*approved, w);
            if (!diff.added && !diff.removed && !diff.updated && !diff.changedIntent && !diff.objects &&
                !diff.parts)
                return "Approved design " + revision;
        }
        return "Draft based on " + revision;
    }
    auto package = w.extensions.constFind("WorkPackage");
    if (package != w.extensions.cend())
        return "Approval " + package->text("Approval") + "   ·   Survey " + package->text("Survey");
    return "Working draft";
}

void validate(const PhasePlan &plan) {
    if (plan.rows.size() > 1024)
        fail("Use up to 1,024 phases.");
    int regions = 0;
    for (const auto &row : plan.rows) {
        if (row.scope < PhaseScope::All || row.scope > PhaseScope::Furnishings)
            fail("Unknown phase work type.");
        if (row.crew.trimmed().isEmpty() || row.name.trimmed().isEmpty() || row.crew.size() > 80 ||
            row.name.size() > 80)
            fail("Use 1–80 characters for each phase and crew name.");
        if (row.areas.empty() && &row != &plan.rows.last())
            fail("Only the last phase can take the remaining blocks.");
        for (auto b : row.areas) {
            if (++regions > 8192 || !b.valid() || !legal(b.lo) || !legal(b.hi))
                fail("Use up to 8,192 phase regions inside the project limits.");
        }
    }
}

// One owner per occupied cell, independent of how many boxes in a phase
// contain it. A later overlapping phase records an extra claim, never a
// second delivery. The user must approve that priority before issuing sheets.
template <class Fn> PhaseReview assign(const World &w, const PhasePlan &plan, Fn visit) {
    validate(plan);
    PhaseReview result;
    result.priorityApproved = plan.prioritize;
    result.revision = revisionSource(w);
    result.assigned.fill(0, plan.rows.size());
    result.assignedTasks.fill(0, plan.rows.size());
    result.overlaps.fill(0, plan.rows.size());
    QMap<QString, QHash<Id, qint64>> totals;
    int fallback = plan.rows.empty() || !plan.rows.last().areas.empty() ? -1 : int(plan.rows.size() - 1);
    if (fallback >= 0 && plan.rows.last().scope == PhaseScope::Furnishings)
        fallback = -1;
    QList<std::pair<int, Box>> candidates;
    for (const auto &[key, chunk] : w.chunks) {
        Pos origin = key * 16;
        Box sectionBox(origin, origin + 15);
        candidates.clear();
        for (int i = 0; i < plan.rows.size(); ++i) {
            if (plan.rows[i].scope == PhaseScope::Furnishings)
                continue;
            for (auto b : plan.rows[i].areas)
                if (b.intersects(sectionBox))
                    candidates.append({i, b});
        }
        for (int j = 0; j < 4096; ++j) {
            auto id = chunk->cells[j];
            if (!id)
                continue;
            Pos p = origin + local(j);
            int owner = -1, last = -1;
            for (const auto &[i, b] : std::as_const(candidates)) {
                if (last == i || !b.has(p))
                    continue;
                last = i;
                if (owner < 0)
                    owner = i;
                else {
                    ++result.overlaps[i];
                    ++result.duplicates;
                    if (!result.conflict)
                        result.conflict = p;
                }
            }
            if (owner < 0)
                owner = fallback;
            if (owner < 0) {
                ++result.gaps;
                if (!result.gap)
                    result.gap = p;
            } else {
                ++result.assigned[owner];
                ++totals[plan.rows[owner].crew][id];
                visit(owner, p, id);
            }
        }
    }
    for (auto [crew, counts] : std::as_const(totals).asKeyValueRange())
        result.crews.insert(crew, planMaterials(counts));
    result.tasks = furnishingTasks(w);
    for (auto &task : result.tasks) {
        for (int i = 0; i < plan.rows.size(); ++i) {
            const auto &phase = plan.rows[i];
            if (phase.scope == PhaseScope::Blocks)
                continue;
            if (phase.areas.empty() ? task.phase >= 0 : !std::ranges::any_of(phase.areas, [&](Box b) {
                    return b.has(task.at);
                }))
                continue;
            if (task.phase >= 0) {
                ++result.repeatedTasks;
                ++result.overlaps[i];
                if (!result.conflict)
                    result.conflict = task.at;
                continue;
            }
            task.phase = i;
            task.crew = phase.crew;
            task.phaseName = phase.name;
            ++result.assignedTasks[i];
            if (!result.crews.contains(phase.crew))
                result.crews.insert(phase.crew, MaterialPlan{});
        }
        if (task.phase < 0) {
            ++result.missingTasks;
            if (!result.gap)
                result.gap = task.at;
        }
    }
    return result;
}
} // namespace

PhasePlan readPhases(const World &w) {
    PhasePlan plan;
    auto it = w.extensions.constFind(extension);
    if (it == w.extensions.cend())
        return plan;
    if ((it->value("Version") != 1 && it->value("Version") != 2) || it->at("Rows").type != 9)
        fail("Unknown construction plan format.");
    plan.prioritize = it->value("Prioritize");
    for (const auto &r : it->at("Rows").list) {
        BuildPhase phase{r.text("Name"), r.text("Crew"), {}, PhaseScope(r.value("Scope"))};
        if (r.at("Areas").type != 9)
            fail("Missing phase regions.");
        for (const auto &a : r.at("Areas").list)
            phase.areas.append(metadata::box(a));
        plan.rows.append(std::move(phase));
    }
    validate(plan);
    return plan;
}

void setPhases(World &w, const PhasePlan &plan) {
    validate(plan);
    if (plan.rows.isEmpty()) {
        w.extensions.remove(extension);
        return;
    }
    Tag t;
    t["Version"] = 1;
    t["Prioritize"] = int(plan.prioritize);
    auto &list = t["Rows"] = Tag::array();
    for (auto &row : plan.rows) {
        Tag r;
        r["Name"] = row.name;
        r["Crew"] = row.crew;
        if (row.scope != PhaseScope::All) {
            t["Version"] = 2;
            r["Scope"] = int(row.scope);
        }
        auto &areas = r["Areas"] = Tag::array();
        for (auto b : row.areas)
            areas.list.push_back(metadata::box(b));
        list.list.push_back(std::move(r));
    }
    w.extensions[extension] = std::move(t);
}

PhasePlan phasesFromParts(const World &w) {
    PhasePlan plan;
    for (const auto &part : w.parts) {
        BuildPhase row{part.name, "Crew A", {}};
        for (int i = -1; i < part.copies.size(); ++i)
            row.areas.append(part.occurrence(i));
        plan.rows.append(std::move(row));
    }
    return plan;
}

PhasePlan splitPhases(Box area, int axis) {
    if (axis < 0 || axis > 2 || area.size()[axis] < 2)
        fail("Choose a longer axis to split.");
    Box a = area, b = area;
    b.lo[axis] += area.size()[axis] / 2;
    a.hi[axis] = b.lo[axis] - 1;
    const QStringList first = {"West", "Lower", "North"}, second = {"East", "Upper", "South"};
    return {{{first[axis], "Crew A", {a}}, {second[axis], "Crew B", {b}}}};
}

PhaseReview auditPhases(const World &w, const PhasePlan &plan) {
    return assign(w, plan, [](int, Pos, Id) {});
}

QByteArray crewInventory(const PhaseReview &review) {
    if ((review.duplicates || review.repeatedTasks) && !review.priorityApproved)
        fail("Resolve overlapping work or approve phase order before exporting.");
    if (review.gaps || review.missingTasks)
        fail("Assign all blocks and furnishing tasks before exporting.");
    QByteArray bytes("Revision,Crew,Category,Item or action,Quantity,Stack size,Full stacks,Loose "
                     "items,Phase,X,Y,Z,Instructions\r\n");
    auto quote = [](QString text) {
        if (!text.trimmed().isEmpty() && QString("=+-@").contains(text.trimmed().front()))
            text.prepend('\'');
        return "\"" + text.replace("\"", "\"\"").toUtf8() + "\"";
    };
    for (auto [name, materials] : review.crews.asKeyValueRange()) {
        for (auto [item, count] : materials.inventory.asKeyValueRange()) {
            int n = stackLimit(item);
            bytes += quote(review.revision) + "," + quote(name) + ",Item," + quote(item) + "," +
                     QByteArray::number(count) + "," + QByteArray::number(n) + "," +
                     QByteArray::number(count / n) + "," + QByteArray::number(count % n) + ",,,,,\r\n";
        }
        for (auto [task, count] : materials.actions.asKeyValueRange())
            bytes += quote(review.revision) + "," + quote(name) + ",Action," + quote(task) + "," +
                     QByteArray::number(count) + ",,,,,,,,\r\n";
    }
    for (const auto &task : review.tasks)
        bytes += quote(review.revision) + "," + quote(task.crew) + "," + quote(task.category) + "," +
                 quote(task.item) + "," + QByteArray::number(task.quantity) + ",,,," + quote(task.phaseName) +
                 "," + coords(task.at, ",").toUtf8() + "," + quote(task.instruction) + "\r\n";
    return bytes;
}

namespace {
constexpr int columns = 32, rows = 24;
struct Page {
    int phase;
    Box area;
    QList<std::pair<Pos, Id>> cells;
};

void paginate(QList<Page> &out, Page page) {
    if (page.cells.empty())
        return;
    QSet<Id> types;
    for (auto [p, id] : std::as_const(page.cells))
        types.insert(id);
    // Split a detailed tile again so every sheet has a local, readable key.
    if (types.size() > 10) {
        auto b = page.area;
        int axis = b.size().x >= b.size().z ? 0 : 2;
        Page left{page.phase, b, {}}, right{page.phase, b, {}};
        right.area.lo[axis] += b.size()[axis] / 2;
        left.area.hi[axis] = right.area.lo[axis] - 1;
        for (auto cell : std::as_const(page.cells))
            (left.area.has(cell.first) ? left : right).cells.append(cell);
        paginate(out, std::move(left));
        paginate(out, std::move(right));
        return;
    }
    if (out.size() >= 8192)
        fail("The plan exceeds 8,192 sheets. Divide it into smaller projects.");
    out.append(std::move(page));
}

QString symbol(int i) {
    QString text;
    do {
        text.prepend(QChar('A' + i % 26));
        i = i / 26 - 1;
    } while (i >= 0);
    return text;
}

void paintSheet(QPainter &p, const QString &title, const BuildPhase &phase, const Page &page,
                const LayerIndex &index, int sheet, int total) {
    constexpr int x0 = 109, y0 = 220, step = 27, side = 1002;
    const QColor ink("#16272f"), muted("#476372"), accent("#14685e");
    auto font = [&](int size, bool bold = false) {
        auto f = QApplication::font();
        f.setPixelSize(size);
        f.setBold(bold);
        p.setFont(f);
    };
    auto label = [&](QRect rect, QString text, int size, bool bold = false) {
        font(size, bold);
        p.drawText(rect, Qt::AlignVCenter | Qt::AlignLeft,
                   p.fontMetrics().elidedText(text, Qt::ElideRight, rect.width()));
    };
    auto b = page.area;
    p.setPen(accent);
    label({18, 8, 1140, 28}, title, 16, true);
    label({1170, 8, 250, 28}, QString("SHEET   %1 / %2").arg(sheet).arg(total), 18, true);
    p.setPen(ink);
    label({18, 42, 970, 38}, QString("%1    ·    %2").arg(page.phase + 1).arg(phase.name), 28, true);
    label({side, 42, 423, 38}, phase.crew, 23, true);
    p.setPen(muted);
    label({18, 86, 965, 29},
          QString("Y = %1       X  %2 to %3       Z  %4 to %5       %6 blocks")
              .arg(b.lo.y)
              .arg(b.lo.x)
              .arg(b.hi.x)
              .arg(b.lo.z)
              .arg(b.hi.z)
              .arg(page.cells.size()),
          18, true);
    label({side, 86, 423, 29}, "State and quantity", 18, true);
    p.setPen(QPen(accent, 2));
    p.drawLine(18, 122, 1422, 122);

    QMap<int, Id> types;
    QHash<Id, int> counts;
    font(14, true);
    for (const auto &[pos, id] : page.cells) {
        int n = index.symbols.value(id);
        types.insert(n, id);
        counts[id]++;
        QRect cell(x0 + (pos.x - b.lo.x) * step, y0 + (pos.z - b.lo.z) * step, step, step);
        p.fillRect(cell, QColor::fromHsv(n * 137 % 360, 62, 247));
        p.setPen(ink);
        auto code = symbol(n);
        font(code.size() <= 2 ? 14 : code.size() == 3 ? 11 : 9, true);
        p.drawText(cell, Qt::AlignCenter, code);
    }
    font(14);
    for (int a : {0, 2}) {
        for (int i = 0; i <= b.size()[a]; ++i) {
            int value = b.lo[a] + i;
            int x = x0 + (a == 0 ? i * step : 0), y = y0 + (a == 2 ? i * step : 0);
            bool major = value % 5 == 0 || i == 0 || i == b.size()[a];
            p.setPen(QPen(major ? muted : QColor("#b7c8ce"), major ? 1.4 : 0.65));
            p.drawLine(x, y, x + (a == 2 ? b.size().x * step : 0), y + (a == 0 ? b.size().z * step : 0));
            if (i == b.size()[a])
                continue;
            p.setPen(ink);
            p.save();
            p.translate(x, y);
            if (a == 0) {
                p.rotate(-90);
                p.drawText(QRect{5, 0, 90, step}, Qt::AlignVCenter | Qt::AlignLeft, QString::number(value));
            } else
                p.drawText(QRect{-99, 0, 92, step}, Qt::AlignVCenter | Qt::AlignRight,
                           QString::number(value));
            p.restore();
        }
    }

    int y = 146;
    for (auto [n, id] : types.asKeyValueRange()) {
        auto text = layerState(id);
        if (text.startsWith("minecraft:"))
            text.remove(0, 10);
        QRect chip(side, y, 55, 26);
        p.fillRect(chip, QColor::fromHsv(n * 137 % 360, 62, 247));
        p.setPen(ink);
        font(14, true);
        p.drawText(chip, Qt::AlignCenter, symbol(n));
        p.drawText(QRect{1372, y, 48, 26}, Qt::AlignRight | Qt::AlignVCenter,
                   QString::number(counts.value(id)));
        font(15);
        constexpr int wrap = Qt::TextWrapAnywhere | Qt::TextWordWrap;
        QRect rect(side + 66, y + 3, 296, 760);
        int height = p.boundingRect(rect, wrap, text).height();
        if (y + height > 920)
            fail("A block-state label exceeds the printable key. Shorten custom state names.");
        p.drawText(rect, wrap, text);
        y += std::max(40, height + 15);
    }
    p.setPen(QPen(accent, 2));
    p.drawLine(18, 934, 1422, 934);
    p.setPen(ink);
    label({18, 943, 940, 34},
          "North is up    ·    X increases right    ·    Z increases down    ·    One block per square", 16,
          true);
    label({side, 943, 425, 34}, "Leave blank cells unchanged.", 16, true);
}

struct TaskPage {
    int phase;
    QList<std::pair<int, int>> rows; // task index, wrapped height
};
QString taskLabel(const Furnishing &f) {
    return f.category + "   ·   " + QString::number(f.quantity) + " × " + f.item;
}
constexpr int wrapText = Qt::TextWrapAnywhere | Qt::TextWordWrap;
QList<TaskPage> taskPages(const PhaseReview &review, const QFontMetrics &metrics) {
    QList<TaskPage> out;
    QMap<int, QList<int>> order;
    for (int i = 0; i < review.tasks.size(); ++i)
        order[review.tasks[i].phase].append(i);
    for (auto [phase, indices] : order.asKeyValueRange()) {
        int remaining = 0;
        for (auto index : indices) {
            const auto &f = review.tasks[index];
            int height =
                22 + std::max({36, metrics.boundingRect({0, 0, 415, 840}, wrapText, taskLabel(f)).height(),
                               metrics.boundingRect({0, 0, 725, 840}, wrapText, f.instruction).height()});
            if (height > 800)
                fail("A furnishing instruction exceeds one page. Use the crew CSV for the complete text.");
            if (height > remaining) {
                if (out.size() >= 8192)
                    fail("Too many furnishing pages. Divide the project into smaller sections.");
                out.append(TaskPage{phase, {}});
                remaining = 800;
            }
            out.last().rows.append({index, height});
            remaining -= height;
        }
    }
    return out;
}

void printTasks(QPainter &p, const PhaseReview &review, const BuildPhase &phase, const TaskPage &page,
                int sheet, int total, QFont textFont) {
    const QColor accent("#14685e"), ink("#16272f");
    auto titleFont = textFont;
    titleFont.setBold(true);
    titleFont.setPixelSize(22);
    p.setFont(titleFont);
    p.setPen(accent);
    p.drawText(20, 36, "FURNISHINGS");
    p.drawText(1170, 36, QString("SHEET   %1 / %2").arg(sheet).arg(total));
    p.setPen(ink);
    p.drawText(20, 78,
               p.fontMetrics().elidedText(phase.name + "    ·    " + phase.crew, Qt::ElideRight, 1390));
    p.setFont(textFont);
    p.drawText(20, 122, "X, Y, Z");
    p.drawText(240, 122, "Task and quantity");
    p.drawText(685, 122, "Instructions");
    int y = 140;
    for (auto [i, height] : page.rows) {
        const auto &f = review.tasks[i];
        p.setPen(accent);
        p.drawLine(18, y, 1422, y);
        p.setPen(ink);
        p.drawText(QRect{20, y + 10, 200, height - 12}, wrapText, coords(f.at, ", "));
        p.drawText(QRect{240, y + 10, 415, height - 12}, wrapText, taskLabel(f));
        p.drawText(QRect{685, y + 10, 725, height - 12}, wrapText, f.instruction);
        y += height;
    }
    p.setPen(accent);
    p.drawText(20, 975, p.fontMetrics().elidedText(review.revision, Qt::ElideRight, 1390));
}
} // namespace

int printPhases(QIODevice &device, const World &w, const PhasePlan &plan) {
    Box b = w.bounds();
    auto index = indexLayers(w, b);
    // Keep a common grid across phases and levels. Empty tiles cost no pages.
    std::map<std::array<int, 4>, Page> tiles;
    auto review = assign(w, plan, [&](int phase, Pos p, Id id) {
        int col = (p.x - b.lo.x) / columns, row = (p.z - b.lo.z) / rows;
        auto &page = tiles[{phase, p.y, row, col}];
        if (page.cells.empty()) {
            if (tiles.size() > 8192)
                fail("The plan exceeds 8,192 sheets. Divide it into smaller projects.");
            Pos start(b.lo.x + col * columns, p.y, b.lo.z + row * rows);
            page.phase = phase;
            page.area = Box(start, glm::min(b.hi, start + Pos(columns - 1, 0, rows - 1)));
        }
        page.cells.append({p, index.equivalent.value(id, id)});
    });
    if (!review.ready(plan) || (tiles.empty() && review.tasks.empty()))
        fail("Assign each block and furnishing task once before exporting sheets.");
    QList<Page> pages;
    for (auto &[key, page] : tiles)
        paginate(pages, std::move(page));
    QPdfWriter pdf(&device);
    pdf.setTitle(w.title);
    pdf.setCreator("Strata");
    pdf.setResolution(144);
    pdf.setPageSize(QPageSize(QPageSize::A4));
    pdf.setPageOrientation(QPageLayout::Landscape);
    pdf.setPageMargins(QMarginsF(9, 9, 9, 9));
    QPainter painter(&pdf);
    if (!painter.isActive())
        fail("Could not start the PDF.");
    QFont taskFont = QApplication::font();
    taskFont.setPixelSize(17);
    auto schedule = taskPages(review, QFontMetrics(taskFont, &pdf));
    int total = pages.size() + schedule.size();
    for (int i = 0; i < total; ++i) {
        if (i && !pdf.newPage())
            fail("Could not write the next sheet.");
        painter.setWindow(0, 0, 1440, 1000);
        if (i >= pages.size()) {
            const auto &page = schedule.at(i - pages.size());
            printTasks(painter, review, plan.rows.at(page.phase), page, i + 1, total, taskFont);
            continue;
        }
        const auto &page = pages.at(i);
        paintSheet(painter, review.revision + "    ·    " + w.title, plan.rows[page.phase], page, index,
                   i + 1, total);
    }
    if (!painter.end())
        fail("Could not complete the PDF.");
    return total;
}

void showPhases(Editor &e) {
    auto &w = e.w;
    PhasePlan plan;
    try {
        plan = readPhases(w);
    } catch (const std::exception &ex) {
        QMessageBox::warning(&e, "Construction phases", ex.what());
        return;
    }
    PhaseReview review;
    QDialog d(&e);
    d.setObjectName("phaseDialog");
    d.setWindowTitle("Construction phases");
    d.resize(QSize(980, 600).boundedTo(e.size() - QSize(32, 60)));
    auto layout = new QVBoxLayout(&d);
    layout->setContentsMargins(18, 16, 18, 16);
    layout->setSpacing(12);
    auto summary = new QLabel;
    summary->setObjectName("phaseSummary");
    summary->setStyleSheet("font-weight:600; font-size:15px");
    layout->addWidget(summary);
    auto intro = new QLabel("Double-click a phase or crew name to edit it. Regions use fixed project "
                            "coordinates, independent of parts.");
    if (siteContext(w))
        intro->setText("Phases cover all occupied design cells, including unchanged site placements. For "
                       "remaining work and materials, use Construction progress.");
    intro->setWordWrap(true);
    layout->addWidget(intro);

    auto button = [](QHBoxLayout *row, QString key, QString label) {
        auto b = new QPushButton(label);
        b->setAutoDefault(false);
        b->setObjectName("phase" + key);
        row->addWidget(b);
        return b;
    };
    auto tools = new QHBoxLayout;
    layout->addLayout(tools);
    auto parts = button(tools, "Parts", "Use parts");
    parts->setEnabled(!w.parts.empty());
    auto split = button(tools, "Split", "Split into two crews");
    auto axis = new QComboBox;
    axis->addItems({"West / east", "Lower / upper", "North / south"});
    auto size = deliveryBounds(w).size();
    axis->setCurrentIndex(size.x >= size.z && size.x >= size.y ? 0 : size.z >= size.y ? 2 : 1);
    tools->addWidget(axis);
    tools->addStretch();
    auto add = button(tools, "Add", "Add selection");
    add->setEnabled(w.selection.has_value());
    auto rest = button(tools, "Rest", "Assign remaining");
    auto furnish = button(tools, "Furnish", "Separate furnishings");
    furnish->setVisible(!w.entities.list.empty() || std::ranges::any_of(w.chunks, [](const auto &chunk) {
        return !chunk.second->tiles.empty();
    }));

    auto body = new QHBoxLayout;
    layout->addLayout(body, 1);
    auto left = new QVBoxLayout;
    auto right = new QVBoxLayout;
    body->addLayout(left, 3);
    body->addLayout(right, 2);
    auto makeTable = [](QVBoxLayout *box, QString key, QStringList columns) {
        auto table = new QTableWidget(0, columns.size());
        table->setObjectName(key);
        table->setHorizontalHeaderLabels(columns);
        table->horizontalHeader()->setSectionResizeMode(QHeaderView::ResizeToContents);
        table->horizontalHeader()->setSectionResizeMode(0, QHeaderView::Stretch);
        table->verticalHeader()->setDefaultSectionSize(34);
        table->setSelectionBehavior(QAbstractItemView::SelectRows);
        table->setSelectionMode(QAbstractItemView::SingleSelection);
        table->setShowGrid(false);
        box->addWidget(table, 1);
        return table;
    };
    auto table = makeTable(left, "phaseTable", {"Phase", "Crew", "Blocks", "Extra claims", "Details"});
    table->horizontalHeader()->setSectionResizeMode(1, QHeaderView::Stretch);
    table->verticalHeader()->setStyleSheet("QHeaderView{background:#181b20;}");
    auto order = new QHBoxLayout;
    left->addLayout(order);
    auto up = button(order, "Up", "Move up");
    auto down = button(order, "Down", "Move down");
    auto remove = button(order, "Remove", "Remove");
    order->addStretch();
    auto locate = button(order, "Locate", "Locate overlap");
    locate->setToolTip("Save the plan and select a problem cell in the editor.");
    auto scope = new QComboBox;
    scope->setObjectName("phaseScope");
    scope->addItems({"Blocks and furnishings", "Blocks only", "Furnishings only"});
    left->addWidget(scope);
    auto priority = new QCheckBox("Give overlapping work to the earliest phase");
    priority->setObjectName("phasePriority");
    left->addWidget(priority);
    auto crews = new QComboBox;
    crews->setObjectName("phaseCrew");
    right->addWidget(crews);
    auto items = makeTable(right, "phaseInventory", {"Item or action", "Qty", "Stacks or XYZ"});
    items->setEditTriggers(QAbstractItemView::NoEditTriggers);
    items->verticalHeader()->hide();

    auto note = new QLabel;
    note->setWordWrap(true);
    note->setTextFormat(Qt::PlainText);
    layout->addWidget(note);
    auto footer = new QHBoxLayout;
    layout->addLayout(footer);
    auto csv = button(footer, "CSV", "Crew inventory CSV…");
    auto pdf = button(footer, "PDF", "Print sheets to PDF…");
    footer->addStretch();
    auto cancel = button(footer, "Cancel", "Cancel");
    auto save = button(footer, "Save", "Save phases");
    save->setStyleSheet("QPushButton{background:#65e4bc;color:#102d27;font-weight:700;padding:7px 14px;}");

    auto showCrew = [&] {
        items->setRowCount(0);
        auto it = review.crews.constFind(crews->currentData().toString());
        if (it == review.crews.cend())
            return;
        auto fill = [&](const Quantities &list, bool action) {
            for (auto [key, n] : list.asKeyValueRange()) {
                int row = items->rowCount(), limit = stackLimit(key);
                items->insertRow(row);
                auto text = key.startsWith("minecraft:") ? key.mid(10).replace('_', ' ') : key;
                auto label = new QTableWidgetItem(text);
                label->setToolTip(key);
                items->setItem(row, 0, label);
                items->setItem(row, 1, new QTableWidgetItem(number(n)));
                items->setItem(row, 2,
                               new QTableWidgetItem(action ? "Task" : number((n + limit - 1) / limit)));
            }
        };
        fill(it->inventory, false);
        fill(it->actions, true);
        for (const auto &f : std::as_const(review.tasks)) {
            if (f.crew != it.key())
                continue;
            auto row = items->rowCount();
            items->insertRow(row);
            auto name = new QTableWidgetItem(f.category + " · " + f.item.section(':', -1));
            const auto info = f.phaseName + "\n" + coords(f.at, ", ") + "\n" + f.instruction;
            name->setToolTip(Qt::convertFromPlainText(info));
            items->setItem(row, 0, name);
            items->setItem(row, 1, new QTableWidgetItem(number(f.quantity)));
            items->setItem(row, 2, new QTableWidgetItem(coords(f.at, ", ")));
        }
    };
    auto controls = [&] {
        int i = table->currentRow();
        int n = plan.rows.size();
        if (i >= n)
            i = -1;
        const QSignalBlocker blocker(scope);
        scope->setEnabled(i >= 0);
        scope->setCurrentIndex(i >= 0 ? int(plan.rows[i].scope) : -1);
        bool fixed = i >= 0 && !plan.rows[i].areas.empty();
        up->setEnabled(fixed && i > 0);
        down->setEnabled(fixed && i + 1 < n && !plan.rows[i + 1].areas.empty());
        remove->setEnabled(i >= 0);
        auto regions = 0;
        for (auto &row : std::as_const(plan.rows))
            regions += row.areas.size();
        add->setEnabled(w.selection.has_value() && n < 1024 && regions < 8192);
        rest->setEnabled(n < 1024 && (review.gaps || review.missingTasks) &&
                         (!n || !plan.rows.last().areas.empty()));
    };
    auto refresh = [&](int row) {
        review = auditPhases(w, plan);
        bool empty = !w.count && review.tasks.empty();
        bool ready = !empty && review.ready(plan);
        auto claims = review.duplicates + review.repeatedTasks;
        summary->setText(QString("%1 blocks   ·   %2 furnishing tasks   ·   Unassigned %3 blocks and %4 "
                                 "tasks   ·   %5 extra claims%6")
                             .arg(number(w.count), number(review.tasks.size()), number(review.gaps),
                                  number(review.missingTasks), number(claims),
                                  claims && plan.prioritize ? " resolved" : ""));
        if (empty)
            note->setText("Add blocks or furnishings to prepare a construction plan.");
        else if (claims && !plan.prioritize)
            note->setText("Counts preview the earliest phase winning each overlap. Approve this order or "
                          "change the regions before export.");
        else if (review.gaps || review.missingTasks)
            note->setText("Locate a gap, change the selected phase’s scope or assign the remaining work.");
        else
            note->setText("Each block and task is assigned once. Hover over a furnishing for instructions. "
                          "Both exports include the schedule.");
        QSignalBlocker blockTable(table), blockCombo(crews), blockCheck(priority);
        priority->setChecked(plan.prioritize);
        table->setRowCount(plan.rows.size());
        for (int i = 0; i < plan.rows.size(); ++i) {
            const auto &phase = plan.rows[i];
            auto name = new QTableWidgetItem(phase.name);
            auto text = phase.areas.isEmpty() ? QString("All remaining work")
                                              : QString("%1 regions").arg(phase.areas.size());
            if (!phase.areas.isEmpty()) {
                auto b = phase.areas.first();
                text += "\n" + coords(b.lo, ", ") + "  to  " + coords(b.hi, ", ");
            }
            name->setToolTip(text);
            table->setItem(i, 0, name);
            table->setItem(i, 1, new QTableWidgetItem(phase.crew));
            for (int j : {2, 3, 4}) {
                auto field = new QTableWidgetItem(number(j == 2   ? review.assigned[i]
                                                         : j == 3 ? review.overlaps[i]
                                                                  : review.assignedTasks[i]));
                field->setFlags(field->flags() & ~Qt::ItemIsEditable);
                if (j == 3 && review.overlaps[i] && !plan.prioritize)
                    field->setForeground(QColor("#ffd58c"));
                table->setItem(i, j, field);
            }
        }
        if (!plan.rows.empty())
            table->setCurrentCell(std::clamp(row, 0, int(plan.rows.size() - 1)), 0);
        controls();
        auto crew = crews->currentData();
        crews->clear();
        for (auto &name : review.crews.keys())
            crews->addItem("Inventory   ·   " + name, name);
        crews->setCurrentIndex(std::max(0, crews->findData(crew)));
        showCrew();
        locate->setEnabled(review.gap || review.conflict);
        locate->setText(review.gap ? "Locate gap" : "Locate overlap");
        csv->setEnabled(ready);
        pdf->setEnabled(ready);
    };
    auto replace = [&] {
        return plan.rows.empty() ||
               QMessageBox::question(&d, "Replace phases",
                                     "Replace the current phase list? The model and parts stay unchanged.") ==
                   QMessageBox::Yes;
    };
    auto apply = [&] {
        e.apply("Construction phases", [&] { setPhases(w, plan); });
        d.accept();
    };
    auto move = [&](int by) {
        int i = table->currentRow();
        plan.rows.swapItemsAt(i, i + by);
        refresh(i + by);
    };
    auto output = [&](bool sheets) {
        QString suffix = sheets ? "pdf" : "csv";
        QFileDialog dialog(&d, sheets ? "Save construction sheets" : "Save crew inventory",
                           sheets ? "sheets.pdf" : "crews.csv", sheets ? "PDF (*.pdf)" : "CSV (*.csv)");
        dialog.setAcceptMode(QFileDialog::AcceptSave);
        dialog.setDefaultSuffix(suffix);
        if (!dialog.exec())
            return;
        try {
            QSaveFile file(dialog.selectedFiles().first());
            if (!file.open(QIODevice::WriteOnly))
                fail(file.errorString());
            int pages = 0;
            if (sheets)
                pages = printPhases(file, w, plan);
            else {
                auto data = crewInventory(review);
                if (file.write(data) != data.size())
                    fail(file.errorString());
            }
            if (!file.commit())
                fail(file.errorString());
            note->setText((pages ? QString("Saved %1 sheets in ").arg(pages) : "Saved inventory in ") +
                          file.fileName());
        } catch (const std::exception &ex) {
            QMessageBox::warning(&d, "Export plan", ex.what());
        }
    };
    QObject::connect(parts, &QPushButton::clicked, &d, [&] {
        if (replace()) {
            plan = phasesFromParts(w);
            refresh(0);
        }
    });
    QObject::connect(split, &QPushButton::clicked, &d, [&] {
        if (size[axis->currentIndex()] < 2) {
            note->setText("Choose a longer axis to split.");
            return;
        }
        if (replace()) {
            plan = splitPhases(deliveryBounds(w), axis->currentIndex());
            refresh(0);
        }
    });
    QObject::connect(furnish, &QPushButton::clicked, &d, [&] {
        if (!replace())
            return;
        plan = PhasePlan{{BuildPhase{"Construction", "Crew A", {deliveryBounds(w)}, PhaseScope::Blocks},
                          BuildPhase{"Furnishings", "Crew B", {}, PhaseScope::Furnishings}}};
        refresh(1);
    });
    QObject::connect(scope, &QComboBox::currentIndexChanged, &d, [&](int value) {
        int i = table->currentRow();
        if (i >= 0 && value >= 0) {
            plan.rows[i].scope = PhaseScope(value);
            refresh(i);
        }
    });
    QObject::connect(add, &QPushButton::clicked, &d, [&] {
        int i = plan.rows.size();
        if (i && plan.rows.last().areas.empty())
            --i;
        plan.rows.insert(i, {QString("Phase %1").arg(i + 1), "Crew A", {*w.selection}});
        refresh(i);
    });
    QObject::connect(rest, &QPushButton::clicked, &d, [&] {
        plan.rows.append(BuildPhase{"Remaining blocks", "Crew B", {}});
        refresh(plan.rows.size() - 1);
    });
    QObject::connect(up, &QPushButton::clicked, &d, [&] { move(-1); });
    QObject::connect(down, &QPushButton::clicked, &d, [&] { move(1); });
    QObject::connect(remove, &QPushButton::clicked, &d, [&] {
        int i = table->currentRow();
        plan.rows.removeAt(i);
        refresh(i);
    });
    QObject::connect(table, &QTableWidget::currentCellChanged, &d, controls);
    QObject::connect(table, &QTableWidget::cellChanged, &d, [&](int row, int col) {
        if (row < 0 || col > 1)
            return;
        auto text = table->item(row, col)->text().trimmed();
        auto &target = col == 0 ? plan.rows[row].name : plan.rows[row].crew;
        if (!text.isEmpty())
            target = text.left(80);
        refresh(row);
    });
    QObject::connect(priority, &QCheckBox::toggled, &d, [&](bool checked) {
        plan.prioritize = checked;
        refresh(table->currentRow());
    });
    QObject::connect(crews, &QComboBox::currentIndexChanged, &d, showCrew);
    QObject::connect(locate, &QPushButton::clicked, &d, [&] {
        Pos p = review.gap ? *review.gap : *review.conflict;
        apply();
        e.setSelection(Box(p, p));
        e.v->fit(false);
    });
    QObject::connect(pdf, &QPushButton::clicked, &d, [&] { output(true); });
    QObject::connect(csv, &QPushButton::clicked, &d, [&] { output(false); });
    QObject::connect(save, &QPushButton::clicked, &d, apply);
    QObject::connect(cancel, &QPushButton::clicked, &d, &QDialog::reject);
    try {
        refresh(0);
        d.exec();
    } catch (const std::exception &ex) {
        QMessageBox::warning(&e, "Construction phases", ex.what());
    }
}
