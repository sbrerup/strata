#include "buildinventory.h"
#include "editor.h"
#include "placement.h"

namespace {
struct InventorySearch : QLineEdit {
    Tiles *bar, *catalog = nullptr;
    explicit InventorySearch(Tiles *bar) : bar(bar) {}
    void keyPressEvent(QKeyEvent *key) override {
        if (key->key() == Qt::Key_Down && catalog && !catalog->items.empty()) {
            catalog->setFocus(Qt::TabFocusReason);
            catalog->highlightItem(0);
        } else if (!key->modifiers() && key->key() >= Qt::Key_1 && key->key() <= Qt::Key_9)
            bar->choose(key->key() - Qt::Key_1, false);
        else
            QLineEdit::keyPressEvent(key);
    }
};
} // namespace

void showBuildInventory(Editor &e) {
    QDialog d(&e);
    d.setObjectName("buildInventory");
    d.setWindowTitle("Inventory");
    auto layout = new QVBoxLayout(&d);
    layout->setSizeConstraint(QLayout::SetFixedSize);
    layout->setContentsMargins(18, 16, 18, 16);
    layout->setSpacing(12);
    auto row = [&] {
        auto line = new QHBoxLayout;
        line->setSpacing(10);
        layout->addLayout(line);
        return line;
    };
    auto title = row();
    auto heading = new QLabel("Inventory");
    heading->setObjectName("brand");
    title->addWidget(heading);
    auto count = new QLabel;
    count->setObjectName("tiny");
    title->addWidget(count, 1);
    auto done = new QPushButton("Done");
    done->setObjectName("export");
    done->setAutoDefault(false);
    title->addWidget(done);
    QObject::connect(done, &QPushButton::clicked, &d, &QDialog::accept);

    auto bar = new Tiles(e.assets, true);
    bar->setObjectName("inventoryBar");
    bar->setFixedSize(9 * 56, 56);
    auto tools = row();
    auto search = new InventorySearch(bar);
    search->setObjectName("buildSearch");
    search->setFixedHeight(36);
    search->setPlaceholderText("Search blocks…");
    search->setClearButtonEnabled(true);
    search->addAction(icon("search", "#9ca7b6"), QLineEdit::LeadingPosition);
    tools->addWidget(search, 1);
    auto favorites = new QPushButton(icon("star"), " Favorites");
    favorites->setObjectName("inventoryFavorites");
    favorites->setCheckable(true);
    favorites->setAutoDefault(false);
    favorites->setToolTip("Show favorites only");
    for (auto button : {done, favorites}) {
        button->setFocusPolicy(Qt::TabFocus);
        button->setCursor(Qt::PointingHandCursor);
    }
    tools->addWidget(favorites);

    auto body = row();
    auto catalog = new Tiles(e.assets, false);
    catalog->setObjectName("inventoryCatalog");
    catalog->setFixedSize(5 * 60 + catalog->verticalScrollBar()->sizeHint().width(), 5 * 60);
    body->addWidget(catalog);
    search->setAccessibleName("Inventory search");
    search->catalog = catalog;
    catalog->activated = [&d] { d.accept(); };
    catalog->returnToSearch = [search] { search->setFocus(Qt::TabFocusReason); };
    bar->favorites = catalog->favorites = &e.favs;
    auto panel = new QFrame;
    panel->setObjectName("float");
    body->addWidget(panel, 1);
    auto preview = new QVBoxLayout(panel);
    auto slot = new QLabel;
    slot->setStyleSheet("color:#6de5c1;font-weight:650;");
    auto image = new QLabel;
    auto name = new QLabel;
    name->setObjectName("heading");
    name->setTextFormat(Qt::PlainText);
    name->setWordWrap(true);
    name->setSizePolicy(QSizePolicy::Ignored, QSizePolicy::Preferred);
    auto tip = new QLabel;
    tip->setObjectName("tiny");
    for (auto item : {slot, image, name, tip}) {
        item->setAlignment(Qt::AlignCenter);
        preview->addWidget(item);
    }
    layout->addWidget(bar);
    auto hint =
        new QLabel("1–9   Select slot       Click   Equip       Enter   Equip first match       Esc   Close");
    hint->setObjectName("tiny");
    hint->setAlignment(Qt::AlignCenter);
    layout->addWidget(hint);

    bar->inspected = catalog->inspected = [=, &e](Id id) {
        slot->setText(id ? "Preview" : QString("Slot %1").arg(e.slot + 1));
        if (!id)
            id = e.v->selected;
        image->setPixmap(e.assets.icon(id));
        name->setText(pretty(id));
        name->setToolTip(nameOf(id));
    };
    auto refresh = [&] {
        bar->current = e.slot;
        bar->items = e.hotbar->items;
        bar->viewport()->update();
        catalog->inspected(0);
        catalog->current = catalog->itemFor(e.v->selected, favorites->isChecked());
        catalog->viewport()->update();
        tip->setText("Right-click a block\nto toggle a favorite.");
    };
    auto filter = [&] {
        catalog->items = favorites->isChecked() ? e.favs : e.assets.catalog;
        catalog->match(search->text());
        catalog->emptyHint = favorites->isChecked() && e.favs.isEmpty()
                                 ? "Right-click a block to add your first favorite."
                                 : "No matches. Try another name or clear the filters.";
        auto matches = catalog->items.size();
        count->setText(matches == 1 ? "1 block" : QLocale(QLocale::English).toString(matches) + " blocks");
        catalog->verticalScrollBar()->setValue(0);
        catalog->refresh();
        refresh();
    };
    // Keep the live editor hotbar in sync without switching the underlying editor tool.
    auto choose = [&](Id id, bool right) {
        if (right) {
            e.favorite(id);
            if (favorites->isChecked()) {
                auto y = catalog->verticalScrollBar()->value();
                filter();
                catalog->verticalScrollBar()->setValue(y);
            }
            bar->viewport()->update();
            catalog->viewport()->update();
            tip->setText(e.favs.contains(id) ? "Added to favorites" : "Removed from favorites");
        } else {
            e.use(id);
            refresh();
            search->selectAll();
        }
    };
    bar->choose = [&](int i, bool right) {
        if (!right)
            e.slot = i;
        choose(bar->items[i], right);
    };
    catalog->choose = [&](int i, bool right) {
        auto id = catalog->items[i];
        choose(right || favorites->isChecked() ? id : placementDefault(id), right);
    };
    QObject::connect(favorites, &QPushButton::toggled, &d, filter);
    QObject::connect(search, &QLineEdit::textChanged, &d, filter);
    QObject::connect(search, &QLineEdit::returnPressed, &d, [&] {
        if (!catalog->items.empty()) {
            catalog->choose(0, false);
            d.accept();
        }
    });
    filter();
    search->setFocus();
    d.exec();
}
