#include "buildinventory.h"
#include "editor.h"
#include <QTest>

void testBuildInventory(Editor &e) {
    auto check = [](bool ok, const char *why) {
        if (!ok)
            fail(QString("Build inventory check failed: ") + why);
    };
    check(e.testing, "requires isolated settings");
    const auto original = e.hotbar->items;
    const int slot = e.slot;
    const auto selected = e.v->selected;
    const auto tool = e.v->tool;
    const auto revision = e.w.revision;
    const auto selection = e.w.selection;
    const auto query = e.search->text();
    const auto favorites = e.favs;
    auto open = [&](auto use) {
        bool seen = false;
        QTimer timer;
        timer.setSingleShot(true);
        QObject::connect(&timer, &QTimer::timeout, [&] {
            auto d = qobject_cast<QDialog *>(QApplication::activeModalWidget());
            if (!d)
                return;
            auto search = d->findChild<QLineEdit *>("buildSearch");
            auto bar = d->findChild<QAbstractScrollArea *>("inventoryBar");
            auto catalog = d->findChild<QAbstractScrollArea *>("inventoryCatalog");
            auto filter = d->findChild<QPushButton *>("inventoryFavorites");
            if (search && bar && catalog && filter) {
                seen = true;
                use(d, search, bar->viewport(), catalog->viewport(), filter);
            }
            if (d->isVisible())
                d->reject();
        });
        timer.start(0);
        showBuildInventory(e);
        check(seen, "open picker");
    };
    bool closed = false;
    open([&](auto d, auto search, auto, auto, auto) {
        QTest::keyClick(search, Qt::Key_9);
        QTest::keyClicks(search, "oak leaves");
        QTest::keyClick(search, Qt::Key_Return);
        closed = !d->isVisible();
    });
    auto leaves = block("oak_leaves[persistent=true]");
    check(closed && e.slot == 8 && e.hotbar->items[8] == leaves && e.v->selected == leaves,
          "number key and Enter equip the first prefix match with placement defaults");
    e.favs = {block("oak_stairs[facing=west,half=top]")};
    bool noMatch = false, picked = false;
    open([&](auto d, auto search, auto bar, auto catalog, auto filter) {
        search->setText("no such material");
        QTest::keyClick(search, Qt::Key_Return);
        noMatch = d->isVisible() && e.v->selected == leaves;
        search->clear();
        filter->click();
        QTest::mouseClick(bar, Qt::LeftButton, {}, {20, 20});
        QTest::mouseClick(catalog, Qt::LeftButton, {}, {20, 20});
        picked = e.slot == 0 && e.v->selected == e.favs.first() && e.hotbar->items[0] == e.v->selected;
        QTest::mouseClick(catalog, Qt::RightButton, {}, {20, 20});
        QTest::keyClick(search, Qt::Key_Escape);
        closed = !d->isVisible();
    });
    check(noMatch && picked && closed && e.favs.empty() && e.hotbar->items[8] == leaves,
          "empty search, favorite states, live hotbar, right-click and Esc");
    open([&](auto d, auto search, auto, auto catalog, auto) {
        search->setText("minecraft:stone");
        QTest::keyClick(search, Qt::Key_Down);
        auto tiles = static_cast<Tiles *>(catalog->parentWidget());
        QTest::keyClick(tiles, Qt::Key_Right);
        auto expected = tiles->items.value(1);
        picked = expected && tiles->highlight == 1 && e.v->selected != expected;
        QTest::keyClick(tiles, Qt::Key_Return);
        closed = !d->isVisible() && e.v->selected == expected;
    });
    check(picked && closed, "browse without equipping, Enter confirms the highlighted result");
    check(e.v->tool == tool && e.w.revision == revision && e.w.selection == selection &&
              e.search->text() == query,
          "editor context preserved");
    e.favs = favorites;
    e.filter();
    e.hotbar->items = original;
    e.slot = slot;
    e.use(original[slot]);
    e.use(selected, false);
}
