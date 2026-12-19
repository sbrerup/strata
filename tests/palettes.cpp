#include "editor.h"
#include "palettes.h"

void paletteChecks(Editor &e) {
    auto check = [](bool ok, const char *why) {
        if (!ok)
            fail(QString("Palette check failed: ") + why);
    };
    check(e.testing, "requires isolated settings");
    const auto original = e.hotbar->items;
    const auto slot = e.slot;
    const auto selected = e.v->selected;
    const auto tool = e.v->tool;
    const auto selection = e.w.selection;
    const auto revision = e.w.revision;
    auto open = [&](auto fn) {
        bool seen = false;
        QTimer timer;
        timer.setSingleShot(true);
        QObject::connect(&timer, &QTimer::timeout, [&] {
            auto d = qobject_cast<QDialog *>(QApplication::activeModalWidget());
            if (!d)
                return;
            auto table = d->findChild<QTableWidget *>("paletteTable");
            auto name = d->findChild<QLineEdit *>("paletteName");
            auto save = d->findChild<QPushButton *>("paletteSave");
            auto load = d->findChild<QPushButton *>("export");
            auto remove = d->findChild<QPushButton *>("paletteDelete");
            if (table && name && save && load && remove) {
                seen = true;
                fn(table, name, save, load, remove);
            }
            if (d->isVisible())
                d->reject();
        });
        timer.start(0);
        showPalettes(e);
        check(seen, "open palette controls");
    };
    QList<Id> roof(9, block("spruce_planks"));
    roof[0] = block("spruce_slab[type=top]");
    roof[4] = roof[8] = block("oak_stairs[facing=west,half=top,shape=outer_left]");
    e.hotbar->items = roof;
    e.hotbar->choose(0, false);
    bool saved = false;
    open([&](auto table, auto name, auto save, auto, auto) {
        name->setText("  Roof / trim  ");
        save->click();
        name->setText("roof / TRIM");
        saved = table->rowCount() == 1 && table->item(0, 0)->text() == "Roof / trim" && !save->isEnabled();
    });
    check(saved, "trim and reject duplicate names");
    QList<Id> wall(9, block("cobblestone"));
    wall[4] = block("stone_bricks");
    e.hotbar->items = wall;
    e.hotbar->choose(4, false);
    bool preview = false;
    open([&](auto table, auto name, auto save, auto load, auto) {
        name->setText("Wall");
        save->click();
        if (table->rowCount() != 2)
            return;
        preview = true;
        for (int i = 0; i < 9; ++i) {
            auto cell = table->item(0, i + 1);
            preview = preview && cell && !cell->icon().isNull() && cell->toolTip() == nameOf(roof[i]);
        }
        table->setCurrentCell(0, 5);
        load->click();
    });
    check(preview && e.hotbar->items == roof && e.slot == 4 && e.v->selected == roof[4],
          "all nine icons, duplicate slots, block states and active slot");
    e.use(block("glass"));
    auto answerDelete = [](QPushButton *remove, bool accept) {
        QTimer::singleShot(0, remove, [accept] {
            auto box = qobject_cast<QMessageBox *>(QApplication::activeModalWidget());
            if (!box)
                return;
            if (accept)
                for (auto button : box->buttons())
                    if (box->buttonRole(button) == QMessageBox::DestructiveRole) {
                        button->click();
                        return;
                    }
            box->reject();
        });
        remove->click();
    };
    bool confirmed = false;
    open([&](auto table, auto, auto, auto load, auto remove) {
        if (table->rowCount() != 2 || table->item(0, 5)->toolTip() != nameOf(roof[4]))
            return;
        table->setCurrentCell(0, 0);
        for (bool accept : {false, true}) {
            answerDelete(remove, accept);
            if (table->rowCount() != (accept ? 1 : 2))
                return;
        }
        confirmed = table->item(0, 0)->text() == "Wall";
        table->setCurrentCell(0, 0);
        load->click();
    });
    check(confirmed && e.hotbar->items == wall && e.slot == 4 && e.v->selected == wall[4],
          "independent presets and confirmed deletion");
    bool persisted = false;
    open([&](auto table, auto, auto, auto, auto remove) {
        persisted = table->rowCount() == 1 && table->item(0, 0)->text() == "Wall";
        if (persisted) {
            table->setCurrentCell(0, 0);
            answerDelete(remove, true);
        }
    });
    check(persisted && e.w.selection == selection && e.w.revision == revision,
          "persist outside project without changing the build");
    e.hotbar->items = original;
    e.hotbar->choose(slot, false);
    e.use(selected, false);
    e.chooseTool(tool);
}
