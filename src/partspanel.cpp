#include "partspanel.h"
#include "editor.h"
#include "parts.h"

namespace {
QString partName(Editor &editor, QString title, QString initial) {
    QInputDialog d(&editor);
    d.setWindowTitle(title);
    d.setObjectName("partNameDialog");
    d.setLabelText("Part name");
    d.setTextValue(initial);
    d.setOkButtonText("Save");
    d.setMinimumWidth(360);
    if (auto line = d.findChild<QLineEdit *>())
        line->setMaxLength(80);
    return d.exec() ? d.textValue().trimmed() : QString();
}
} // namespace

void Editor::showParts(bool on) {
    sidebarPages->setCurrentIndex(on ? 1 : 0);
    blocksTab->setChecked(!on);
    partsTab->setChecked(on);
    assistTab->setChecked(false);
    if (on)
        partsPanel->refresh();
    v->setFocus();
}

void Editor::namePart() {
    if (!w.selection) {
        notify("Select a region first  ·  V");
        return;
    }
    auto b = *w.selection;
    auto existing = sourcePart(w, b);
    if (existing >= 0) {
        showParts();
        partsPanel->choose(existing);
        return;
    }
    auto name = partName(*this, "Save selection as part", "Part " + QString::number(w.parts.size() + 1));
    if (name.isEmpty())
        return;
    apply("Save part", [&] {
        w.parts.append({name, b, {}});
        validateParts(w.parts);
    });
    if (int i = sourcePart(w, b); i >= 0) {
        showParts();
        partsPanel->choose(i);
    }
}

PartsPanel::PartsPanel(Editor &e) : editor(e) {
    auto layout = new QVBoxLayout(this);
    layout->setContentsMargins(15, 10, 15, 17);
    layout->setSpacing(10);
    auto hint = [&](QString text) {
        auto l = new QLabel(text);
        l->setObjectName("muted");
        l->setWordWrap(true);
        layout->addWidget(l);
        return l;
    };
    auto button = [&](QLayout *row, QString text, auto fn) {
        auto b = new QPushButton(text);
        b->setFocusPolicy(Qt::TabFocus);
        b->setCursor(Qt::PointingHandCursor);
        connect(b, &QPushButton::clicked, this, fn);
        row->addWidget(b);
        return b;
    };
    create = button(layout, "Save selection as part", [&e] { e.namePart(); });
    create->setIcon(icon("new"));
    empty = hint("Select a region with V or enter its bounds with N. Save it here to return to it later or "
                 "repeat it across the build.");
    empty->setAlignment(Qt::AlignTop | Qt::AlignLeft);
    layout->setStretchFactor(empty, 1);
    tree = new QTreeWidget;
    tree->setObjectName("partsTree");
    tree->setAccessibleName("Parts and linked copies");
    tree->setColumnCount(2);
    tree->setHeaderHidden(true);
    tree->setFrameShape(QFrame::NoFrame);
    tree->setIndentation(16);
    tree->header()->setStretchLastSection(false);
    tree->header()->setSectionResizeMode(0, QHeaderView::Stretch);
    tree->header()->setSectionResizeMode(1, QHeaderView::ResizeToContents);
    tree->setTextElideMode(Qt::ElideRight);
    layout->addWidget(tree, 1);
    details = hint("");
    auto row = new QHBoxLayout;
    layout->addLayout(row);
    frame = button(row, "Frame", [this] { selectCurrent(true); });
    frame->setIcon(icon("focus"));
    stack = button(row, "Stack linked…", [this] {
        auto [i, copy] = current();
        if (i < 0 || copy >= 0)
            return;
        editor.setSelection(editor.w.parts.at(i).source);
        editor.stack(true);
    });
    settings = button(layout, "Pivot and exceptions…", [this] { configurePart(); });
    settings->setObjectName("partSettings");
    refreshCopies = button(layout, "Review updates…", [this] { updateLinked(); });
    refreshCopies->setObjectName("export");
    auto actions = new QHBoxLayout;
    layout->addLayout(actions);
    edit = button(actions, "Rename…", [this] {
        int i = current().first;
        if (i < 0)
            return;
        auto name = partName(editor, "Rename part", editor.w.parts.at(i).name);
        if (!name.isEmpty()) {
            editor.apply("Rename part", [&] {
                editor.w.parts[i].name = name;
                validateParts(editor.w.parts);
            });
            choose(i);
        }
    });
    remove = button(actions, "Forget part", [this] {
        auto [i, copy] = current();
        if (i < 0)
            return;
        editor.apply(copy < 0 ? "Forget part" : "Detach copy", [&] {
            if (copy < 0)
                editor.w.parts.removeAt(i);
            else
                editor.w.parts[i].detach(copy);
        });
        if (copy >= 0)
            choose(i);
        editor.notify(copy < 0 ? "Part forgotten  ·  Blocks kept" : "Copy detached  ·  Blocks kept");
    });
    remove->setObjectName("forgetPart");
    remove->setToolTip("Remove the link and keep the blocks");
    instructions =
        hint("Edit a source in Blocks, then review updates here. Detach a copy to keep a custom version.");
    connect(tree, &QTreeWidget::currentItemChanged, this, [this] { controls(); });
    connect(tree, &QTreeWidget::itemClicked, this, [this] { selectCurrent(false); });
    connect(tree, &QTreeWidget::itemActivated, this, [this] { selectCurrent(true); });
}

std::pair<int, int> PartsPanel::current() const {
    auto item = tree->currentItem();
    if (!item)
        return {-1, -1};
    auto parent = item->parent();
    return {tree->indexOfTopLevelItem(parent ? parent : item), parent ? parent->indexOfChild(item) : -1};
}

void PartsPanel::controls() {
    auto [i, copy] = current();
    empty->setVisible(shown.isEmpty());
    for (auto item : {frame, stack, settings, edit, remove, refreshCopies})
        item->setVisible(!shown.isEmpty());
    tree->setVisible(!shown.isEmpty());
    instructions->setVisible(!shown.isEmpty());
    create->setEnabled(editor.w.selection.has_value());
    frame->setEnabled(i >= 0);
    stack->setEnabled(i >= 0 && copy < 0);
    settings->setEnabled(i >= 0);
    edit->setEnabled(i >= 0 && copy < 0);
    remove->setEnabled(i >= 0);
    remove->setText(copy < 0 ? "Forget part" : "Detach copy");
    refreshCopies->setEnabled(i >= 0 && !shown.at(i).copies.empty());
    details->setVisible(i >= 0);
    if (i >= 0) {
        auto b = shown.at(i).occurrence(copy);
        details->setText(QString(copy < 0 ? "Source" : "Copy") + "  ·  " + dims(b.size()) + "\nOrigin    " +
                         coords(b.lo, "   "));
    }
}

void PartsPanel::refresh() {
    const auto &parts = editor.w.parts;
    if (shown != parts) {
        QSignalBlocker block(tree);
        tree->clear();
        shown = parts;
        // Deleting a row shifts all later indices. Only restore the selected world region.
        QTreeWidgetItem *selected = nullptr;
        for (const auto &part : parts) {
            auto item = new QTreeWidgetItem(
                tree,
                {part.name, part.copies.isEmpty() ? QString() : QString("× %1").arg(part.copies.size() + 1)});
            item->setIcon(0, icon("box", "#6de5c1"));
            item->setToolTip(0, part.name + "  ·  " + dims(part.source.size()));
            if (editor.w.selection == part.source)
                selected = item;
            for (int j = 0; j < part.copies.size(); ++j) {
                auto child =
                    new QTreeWidgetItem(item, {QString("Copy %1    ").arg(j + 1) + coords(part.copies[j])});
                child->setIcon(0, icon("paste"));
                child->setToolTip(0, child->text(0) + "  ·  " + dims(part.occurrence(j).size()));
                if (editor.w.selection == part.occurrence(j))
                    selected = child;
            }
        }
        if (selected && selected->parent())
            selected->parent()->setExpanded(true);
        tree->setCurrentItem(selected);
    }
    controls();
}

void PartsPanel::choose(int index) {
    if (auto item = tree->topLevelItem(index)) {
        item->setExpanded(true);
        tree->setCurrentItem(item);
        selectCurrent(false);
    }
}

void PartsPanel::selectCurrent(bool focus) {
    auto [i, copy] = current();
    if (i < 0)
        return;
    const auto region = shown.at(i).occurrence(copy);
    editor.setSelection(region);
    if (focus) {
        if (editor.v->cut && region.hi.y > editor.v->planeOrigin.y)
            editor.v->layer(editor.v->planeOrigin.y, false);
        editor.v->fit(false);
    }
}

void PartsPanel::updateLinked() {
    int i = current().first;
    if (i < 0)
        return;
    auto part = editor.w.parts.at(i);
    PartChanges diff;
    try {
        diff = compareCopies(editor.w, part, editor.v->connectBlocks);
    } catch (const std::exception &ex) {
        QMessageBox::warning(&editor, "Linked copies", ex.what());
        return;
    }
    if (!diff.total()) {
        editor.notify("All copies match the source");
        return;
    }
    QMessageBox confirm(QMessageBox::Question, "Review linked copies",
                        QString("Update %1 linked copies of “%2”?").arg(part.copies.size()).arg(part.name),
                        QMessageBox::Cancel, &editor);
    confirm.setTextFormat(Qt::PlainText);
    confirm.setInformativeText(QString("%1 additions     %2 replacements     %3 removals     %4 "
                                       "objects\n\nCopies will match the source, "
                                       "including empty cells. Protected exceptions stay in place. Other "
                                       "local edits will be overwritten.")
                                   .arg(diff.added)
                                   .arg(diff.replaced)
                                   .arg(diff.removed)
                                   .arg(diff.objects));
    QStringList summary;
    for (int j = 0; j < part.copies.size(); ++j) {
        auto o = part.orientations.value(j);
        summary << QString("Copy %1   ·   %2   ·   %3°%4   ·   %5 changes   ·   %6 exceptions")
                       .arg(j + 1)
                       .arg(coords(part.copies[j]))
                       .arg(90 * (o & 3))
                       .arg(o & 4 ? " mirrored" : "")
                       .arg(diff.perCopy[j])
                       .arg(part.overrides.value(j).size());
    }
    summary << "\nChanged positions (first 256)";
    for (auto p : diff.sample)
        summary << coords(p);
    confirm.setDetailedText(summary.join("\n"));
    auto ok = confirm.addButton("Update copies", QMessageBox::AcceptRole);
    confirm.setDefaultButton(QMessageBox::Cancel);
    confirm.exec();
    if (confirm.clickedButton() != ok)
        return;
    editor.apply("Update linked copies", [&] { updateCopies(editor.w, part, editor.v->connectBlocks); });
}

void PartsPanel::configurePart() {
    auto [i, copy] = current();
    if (i < 0)
        return;
    auto draft = shown.at(i);
    QDialog d(&editor);
    d.setObjectName("partSettingsDialog");
    d.setWindowTitle(draft.name);
    auto layout = new QVBoxLayout(&d);
    layout->setContentsMargins(20, 18, 20, 18);
    layout->setSpacing(12);
    auto custom = new QCheckBox("Anchor source rotations and reflections at this pivot");
    custom->setChecked(draft.pivotTwice.has_value());
    layout->addWidget(custom);
    auto fields = new QHBoxLayout;
    layout->addLayout(fields);
    QDoubleSpinBox *axis[3];
    for (int a = 0; a < 3; ++a) {
        auto n = axis[a] = new QDoubleSpinBox;
        n->setPrefix(QString("XYZ").mid(a, 1) + "   ");
        n->setDecimals(1);
        n->setSingleStep(.5);
        n->setRange(0, draft.source.size()[a] - 1);
        n->setValue(draft.pivot()[a] * .5);
        n->setEnabled(custom->isChecked());
        connect(custom, &QCheckBox::toggled, n, &QWidget::setEnabled);
        fields->addWidget(n);
    }
    layout->addWidget(
        new QLabel("Local block centers from the minimum corner. Half steps sit between blocks."));
    if (!draft.copies.empty()) {
        auto label = new QLabel;
        label->setWordWrap(true);
        label->setObjectName("muted");
        layout->addWidget(label);
        auto exceptions = new QListWidget;
        exceptions->setAccessibleName("Protected regions in copies");
        layout->addWidget(exceptions);
        auto actions = new QHBoxLayout;
        layout->addLayout(actions);
        auto add = new QPushButton("Protect current selection");
        auto forget = new QPushButton("Remove exception");
        add->setAutoDefault(false);
        forget->setAutoDefault(false);
        actions->addWidget(add);
        actions->addWidget(forget);
        int selected = -1;
        Box local;
        if (auto b = editor.w.selection)
            for (int j = 0; j < draft.copies.size(); ++j) {
                auto region = draft.occurrence(j);
                if (region.has(b->lo) && region.has(b->hi)) {
                    selected = j;
                    local = Box(b->lo - region.lo, b->hi - region.lo);
                    break;
                }
            }
        auto refresh = [=, &draft] {
            exceptions->clear();
            for (auto [j, areas] : draft.overrides.asKeyValueRange())
                for (int k = 0; k < areas.size(); ++k) {
                    auto b = areas.at(k);
                    auto item = new QListWidgetItem(QString("Copy %1    ·    %2    ·    %3")
                                                        .arg(j + 1)
                                                        .arg(coords(draft.copies[j] + b.lo), dims(b.size())),
                                                    exceptions);
                    item->setData(Qt::UserRole, j);
                    item->setData(Qt::UserRole + 1, k);
                }
            exceptions->setVisible(exceptions->count() > 0);
            forget->setEnabled(false);
            add->setEnabled(selected >= 0 && !draft.overrides.value(selected).contains(local));
            label->setText(
                selected < 0 ? "Select a region inside a linked copy to protect it from source updates."
                : add->isEnabled()
                    ? QString("Protect the selected region in copy %1 from source updates.").arg(selected + 1)
                    : "The selected region is protected from source updates.");
        };
        connect(exceptions, &QListWidget::currentRowChanged, &d,
                [forget](int row) { forget->setEnabled(row >= 0); });
        refresh();
        connect(add, &QPushButton::clicked, &d, [=, &draft] {
            draft.overrides[selected].append(local);
            refresh();
        });
        connect(forget, &QPushButton::clicked, &d, [=, &draft] {
            if (auto item = exceptions->currentItem()) {
                int j = item->data(Qt::UserRole).toInt();
                draft.overrides[j].removeAt(item->data(Qt::UserRole + 1).toInt());
                if (draft.overrides[j].empty())
                    draft.overrides.remove(j);
                refresh();
            }
        });
    }
    auto buttons = new QDialogButtonBox(QDialogButtonBox::Save | QDialogButtonBox::Cancel);
    layout->addWidget(buttons);
    connect(buttons, &QDialogButtonBox::accepted, &d, &QDialog::accept);
    connect(buttons, &QDialogButtonBox::rejected, &d, &QDialog::reject);
    if (!d.exec())
        return;
    draft.pivotTwice.reset();
    if (custom->isChecked()) {
        Pos p;
        for (int a = 0; a < 3; ++a)
            p[a] = qRound(axis[a]->value() * 2);
        draft.pivotTwice = p;
    }
    editor.apply("Part settings", [&] {
        editor.w.parts[i] = draft;
        validateParts(editor.w.parts);
    });
}
