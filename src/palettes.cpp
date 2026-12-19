#include "palettes.h"
#include "editor.h"

namespace {
std::unique_ptr<QSettings> paletteSettings(bool testing) {
    if (!testing)
        return std::make_unique<QSettings>();
    static QTemporaryDir temp;
    if (!temp.isValid())
        return {};
    return std::make_unique<QSettings>(temp.filePath("palettes.ini"), QSettings::IniFormat);
}
} // namespace

void showPalettes(Editor &e) {
    auto settings = paletteSettings(e.testing);
    if (!settings) {
        e.notify("Palette storage unavailable");
        return;
    }
    // Store names as map keys rather than QSettings paths so a slash is part of the name.
    constexpr auto key = "hotbarPalettes";
    auto presets = settings->value(key).toMap();
    QStringList current;
    QDialog d(&e);
    d.setObjectName("palettesDialog");
    d.setWindowTitle("Hotbar palettes");
    d.resize(636, 480);
    auto layout = new QVBoxLayout(&d);
    layout->setContentsMargins(18, 16, 18, 16);
    layout->setSpacing(10);
    auto strip = new QHBoxLayout;
    layout->addLayout(strip);
    auto title = new QLabel("Current hotbar");
    title->setObjectName("heading");
    strip->addWidget(title, 1);
    for (Id id : e.hotbar->items) {
        current << nameOf(id);
        auto tile = new QLabel;
        tile->setFixedSize(38, 38);
        tile->setAlignment(Qt::AlignCenter);
        tile->setStyleSheet("background:#272b32;border:1px solid #353a42;border-radius:6px;");
        tile->setPixmap(e.assets.icon(id).scaled(30, 30, Qt::KeepAspectRatio, Qt::SmoothTransformation));
        tile->setToolTip(nameOf(id));
        strip->addWidget(tile);
    }
    auto button = [](QString text, QHBoxLayout *row) {
        auto b = new QPushButton(text);
        b->setAutoDefault(false);
        row->addWidget(b);
        return b;
    };
    auto entry = new QHBoxLayout;
    layout->addLayout(entry);
    auto name = new QLineEdit;
    name->setObjectName("paletteName");
    name->setMaxLength(80);
    name->setPlaceholderText("Name this hotbar…");
    entry->addWidget(name, 1);
    auto save = button("Save palette", entry);
    save->setObjectName("paletteSave");
    auto table = new QTableWidget(0, 10);
    table->setObjectName("paletteTable");
    table->setHorizontalHeaderLabels({"Palette", "1", "2", "3", "4", "5", "6", "7", "8", "9"});
    table->setEditTriggers(QAbstractItemView::NoEditTriggers);
    table->setSelectionMode(QAbstractItemView::SingleSelection);
    table->setSelectionBehavior(QAbstractItemView::SelectRows);
    table->setShowGrid(false);
    table->setIconSize({30, 30});
    table->verticalHeader()->hide();
    table->verticalHeader()->setDefaultSectionSize(42);
    table->horizontalHeader()->setDefaultSectionSize(42);
    table->horizontalHeader()->setSectionResizeMode(QHeaderView::Fixed);
    table->horizontalHeader()->setSectionResizeMode(0, QHeaderView::Stretch);
    layout->addWidget(table, 1);
    auto note = new QLabel;
    note->setObjectName("tiny");
    note->setWordWrap(true);
    layout->addWidget(note);
    auto bottom = new QHBoxLayout;
    layout->addLayout(bottom);
    auto remove = button("Delete…", bottom);
    remove->setObjectName("paletteDelete");
    bottom->addStretch();
    auto close = button("Close", bottom);
    auto load = button("Load palette", bottom);
    load->setObjectName("export");
    auto controls = [&] {
        auto proposed = name->text().trimmed();
        bool duplicate = presets.keys().contains(proposed, Qt::CaseInsensitive);
        save->setEnabled(!proposed.isEmpty() && !duplicate);
        remove->setEnabled(table->currentRow() >= 0);
        load->setEnabled(remove->isEnabled() &&
                         table->item(table->currentRow(), 0)->data(Qt::UserRole).toBool());
        note->setText(duplicate           ? "That name is already in use. Choose another name."
                      : presets.isEmpty() ? "Save the current nine slots to reuse them in other projects."
                                          : "Loading replaces all nine slots and keeps the active slot. "
                                            "Saved palettes stay on this computer.");
    };
    auto refresh = [&](QString selected = {}) {
        QSignalBlocker stop(table);
        table->setRowCount(0);
        auto names = presets.keys();
        names.sort(Qt::CaseInsensitive);
        for (const auto &label : names) {
            int row = table->rowCount();
            table->insertRow(row);
            auto first = new QTableWidgetItem(label);
            first->setToolTip(label);
            table->setItem(row, 0, first);
            const auto items = presets.value(label).toStringList();
            bool valid = items.size() == 9;
            for (int i = 0; i < 9 && valid; ++i) {
                Id id = items[i].isEmpty() ? 0 : block(items[i]);
                valid = id != 0;
                if (valid) {
                    auto cell = new QTableWidgetItem(e.assets.icon(id), "");
                    cell->setToolTip(nameOf(id));
                    cell->setData(Qt::UserRole, id);
                    table->setItem(row, i + 1, cell);
                }
            }
            first->setData(Qt::UserRole, valid);
            if (!valid)
                first->setToolTip("Incomplete palette. Save the hotbar again under a new name.");
            if (label == selected)
                table->setCurrentCell(row, 0);
        }
        controls();
    };
    auto store = [&](QVariantMap next, QString selected = {}) {
        settings->setValue(key, next);
        settings->sync();
        if (settings->status() != QSettings::NoError) {
            note->setText("Could not save palettes to the editor settings.");
            return;
        }
        presets = std::move(next);
        name->clear();
        refresh(selected);
    };
    QObject::connect(name, &QLineEdit::textChanged, &d, controls);
    QObject::connect(name, &QLineEdit::returnPressed, save, &QPushButton::click);
    QObject::connect(table, &QTableWidget::currentCellChanged, &d, controls);
    QObject::connect(save, &QPushButton::clicked, &d, [&] {
        auto next = presets;
        auto label = name->text().trimmed();
        next.insert(label, current);
        store(next, label);
    });
    QObject::connect(remove, &QPushButton::clicked, &d, [&] {
        auto label = table->item(table->currentRow(), 0)->text();
        QMessageBox confirm(QMessageBox::Question, "Delete palette", "Delete “" + label + "”?",
                            QMessageBox::Cancel, &d);
        confirm.setTextFormat(Qt::PlainText);
        auto yes = confirm.addButton("Delete", QMessageBox::DestructiveRole);
        confirm.setDefaultButton(QMessageBox::Cancel);
        confirm.exec();
        if (confirm.clickedButton() == yes) {
            auto next = presets;
            next.remove(label);
            store(next);
        }
    });
    QObject::connect(close, &QPushButton::clicked, &d, &QDialog::reject);
    QObject::connect(load, &QPushButton::clicked, &d, &QDialog::accept);
    QObject::connect(table, &QTableWidget::cellActivated, load, &QPushButton::click);
    refresh();
    if (d.exec() && load->isEnabled()) {
        auto row = table->currentRow();
        for (int i = 0; i < 9; ++i)
            e.hotbar->items[i] = table->item(row, i + 1)->data(Qt::UserRole).toUInt();
        e.hotbar->choose(e.slot, false);
        e.notify("Loaded " + table->item(row, 0)->text());
    }
}
