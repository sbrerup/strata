#include "editor.h"
#include "parts.h"
#include "planning.h"
#include <QTest>

void tutorialRoof(Editor &e, const QDir &output) {
    auto check = [](bool pass, QString step) {
        if (!pass)
            fail("Cottage tutorial · " + step);
    };
    auto &w = e.w;
    auto v = e.v;
    e.load(World{});
    auto open = e.findChild<QAction *>("exampleCottage");
    check(open, "example menu");
    open->trigger();
    QCoreApplication::processEvents();
    check(w.count == 273 && w.parts.size() == 1 && w.parts.first().copies.size() == 8 &&
              w.selection == w.parts.first().source,
          "roof source selected");
    QScopedValueRollback night(v->night, false), shadows(v->shadows, true), ortho(v->ortho, true);
    {
        // Frame the entire facade without losing the source selection for Replace.
        QScopedValueRollback selection(w.selection);
        w.selection.reset();
        v->angle(-1.04f, .46f);
        v->fit(false);
    }
    check(v->renderImage().save(output.filePath("cottage.png")), "spruce roof");

    QTest::keyClick(v, Qt::Key_Slash);
    e.search->setText("oak stairs");
    QTest::keyClick(e.search, Qt::Key_Return);
    e.search->clear();
    check(v->selected == block("oak_stairs") && w.selection == w.parts.first().source, "oak stairs");

    auto capture = [&](QString file, auto show, auto prepare) {
        bool saved = false;
        QTimer timer;
        QObject::connect(&timer, &QTimer::timeout, [&] {
            auto d = qobject_cast<QDialog *>(QApplication::activeModalWidget());
            if (!d)
                return;
            auto ok = saved ? nullptr : prepare(d);
            if (!ok || !ok->isEnabled() || !d->grab().save(output.filePath(file))) {
                d->reject();
                return;
            }
            saved = true;
            ok->click();
        });
        timer.start(1);
        show();
        check(saved, file);
    };
    capture(
        "replace.png", [&] { e.replace(); },
        [](QDialog *d) -> QPushButton * {
            if (d->objectName() != "replaceDialog")
                return nullptr;
            auto source = d->findChild<QComboBox *>();
            if (!source)
                return nullptr;
            source->setCurrentIndex(source->findText("minecraft:spruce_stairs", Qt::MatchStartsWith));
            for (auto box : d->findChildren<QCheckBox *>())
                if (box->text() == "Match all states of this block")
                    box->setChecked(true);
            return d->findChild<QPushButton *>("export");
        });
    auto pending = compareCopies(w, w.parts.first());
    check(planMaterials(w, *w.selection).blocks.value("minecraft:oak_stairs") == 6 &&
              pending.replaced == 48 && pending.total() == 48,
          "six source stairs and 48 pending replacements");

    e.partsTab->click();
    QPushButton *review = nullptr;
    for (auto button : e.sidebarPages->currentWidget()->findChildren<QPushButton *>())
        if (button->text() == "Review updates…")
            review = button;
    check(review && review->isEnabled(), "review button");
    capture(
        "review.png", [&] { review->click(); },
        [](QDialog *d) -> QAbstractButton * {
            auto box = qobject_cast<QMessageBox *>(d);
            if (box && box->informativeText().contains("48 replacements"))
                for (auto button : box->buttons())
                    if (button->text() == "Update copies")
                        return button;
            return nullptr;
        });
    check(!compareCopies(w, w.parts.first()).total() && w.count == 273, "all copies updated");
    check(v->renderImage().save(output.filePath("oak.png")), "oak roof");
    QTemporaryDir tmp;
    check(tmp.isValid(), "export folder");
    auto path = tmp.filePath("oak.litematic");
    writeFile(w, path, deliveryBounds(w));
    auto exported = loadFile(path);
    auto placed = planMaterials(exported, exported.bounds()).blocks;
    check(exported.count == 273 && placed.value("minecraft:oak_stairs") == 54 &&
              placed.value("minecraft:oak_slab") == 9,
          "whole cottage export");
    e.load(World{});
}
