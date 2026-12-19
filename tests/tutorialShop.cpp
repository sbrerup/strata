#include "detailpanel.h"
#include "details.h"
#include "editor.h"
#include "phases.h"
#include "reconcile.h"
#include "revisions.h"
#include <QTest>

void tutorialShop(Editor &e, const QDir &output) {
    auto check = [](bool ok, const QString &what) {
        if (!ok)
            fail("Shop tutorial · " + what);
    };
    auto save = [&](const auto &image, QString file) {
        check(!image.isNull() && image.save(output.filePath(file)), file);
    };
    // Keep failures inside the event callback until the modal loop has returned.
    auto dialog = [&](QString name, auto open, auto use) {
        QString error = "Missing " + name;
        QTimer timer;
        timer.setSingleShot(true);
        QObject::connect(&timer, &QTimer::timeout, [&] {
            auto d = qobject_cast<QDialog *>(QApplication::activeModalWidget());
            if (!d)
                return;
            try {
                check(d->objectName() == name, "Unexpected dialog " + d->windowTitle());
                use(*d);
                error.clear();
            } catch (const std::exception &ex) {
                error = ex.what();
            }
            if (d->isVisible())
                d->reject();
        });
        timer.start(0);
        open();
        check(error.isEmpty(), error);
    };
    auto action = e.findChild<QAction *>("exampleShop");
    check(action, "Furnished Shop menu entry");
    action->trigger();
    auto &w = e.w;
    auto &v = *e.v;
    check(w.count == 68 && w.entities.list.size() == 8 && v.cut && v.planeOrigin.y == 63, "opening view");
    save(v.renderImage(), "shop.png");
    QTest::keyClick(&v, Qt::Key_J);
    check(v.tool == Tool::Detail, "Detail shortcut");

    const Pos display(3, 62, 7), chest(4, 62, 5);
    auto it =
        std::ranges::find_if(w.entities.list, [&](const Tag &obj) { return entityCell(obj) == display; });
    check(it != w.entities.list.end() && it->text("text") == "Market", "west display");
    int index = int(it - w.entities.list.begin());
    dialog(
        "detailPanel", [&] { showDetailPanel(e, index, display); },
        [&](QDialog &d) {
            auto text = d.findChild<QPlainTextEdit *>("displayText");
            auto diff = d.findChild<QPlainTextEdit *>("detailChanges");
            auto apply = d.findChild<QPushButton *>("export");
            check(text && text->toPlainText() == "Market" && diff && apply, "display inspector");
            text->setPlainText("Bakery");
            check(diff->toPlainText().contains("Market  →  Bakery"), "pending text change");
            d.layout()->activate();
            save(d.grab(), "display.png");
            apply->click();
        });
    dialog(
        "detailPanel", [&] { showDetailPanel(e, -1, chest); },
        [&](QDialog &d) {
            auto item = d.findChild<QLineEdit *>("item8");
            auto count = d.findChild<QSpinBox *>("count8");
            auto apply = d.findChild<QPushButton *>("export");
            check(item && item->text() == "diamond" && count && count->value() == 12 && apply, "stock");
            count->setValue(8);
            d.layout()->activate();
            auto slotsTable = qobject_cast<QTableWidget *>(count->parentWidget()->parentWidget());
            check(slotsTable && slotsTable->cellWidget(8, 1) == count, "chest contents");
            slotsTable->verticalScrollBar()->setValue(5);
            check(slotsTable->viewport()->rect().contains(count->geometry().center()), "visible diamond row");
            save(d.grab(), "stock.png");
            apply->click();
        });
    auto original = approvedDesign(w);
    check(original.has_value(), "original approval");
    auto diff = compareDesigns(*original, w);
    check(!diff.added && !diff.removed && diff.updated == 1 && diff.objects && !diff.changedIntent &&
              diff.samples.first() == chest && w.entities.list[index].text("text") == "Bakery",
          "one chest and one display");
    v.angle(-2.22f, .45f);
    v.target = {3.85f, 62.5f, 5.1f};
    v.distance = 7.8f;
    save(v.renderImage(), "bakery.png");
    v.night = true;
    save(v.renderImage(), "night.png");
    v.night = false;
    dialog(
        "revisionsDialog", [&] { showRevisions(e); },
        [&](QDialog &d) {
            auto name = d.findChild<QLineEdit *>("revisionName");
            check(name, "revision name");
            name->setText("Bakery");
            for (auto button : d.findChildren<QPushButton *>())
                if (button->text() == "Approve current") {
                    button->click();
                    return;
                }
            fail("Missing approval button");
        });
    check(reconcileSite(w).approved, "new approval");
    auto plan = readPhases(w);
    auto review = auditPhases(w, plan);
    check(review.ready(plan) && review.tasks.size() == 20 && !review.duplicates && !review.repeatedTasks,
          "crew coverage");
    auto package = remainingWork(w);
    check(package.count == 68 && clearCount(package, deliveryBounds(package)) == 0 &&
              package.entities.list.size() == 8,
          "first installation");
    dialog(
        "phaseDialog", [&] { showPhases(e); },
        [&](QDialog &d) {
            auto crew = d.findChild<QComboBox *>("phaseCrew");
            auto table = d.findChild<QTableWidget *>("phaseInventory");
            check(crew && table && crew->findData("Merchants") >= 0, "merchants");
            crew->setCurrentIndex(crew->findData("Merchants"));
            int diamonds = 0, west = -1;
            for (int row = 0; row < table->rowCount(); ++row) {
                if (table->item(row, 0)->text() != "Stock · diamond")
                    continue;
                int count = table->item(row, 1)->text().toInt();
                diamonds += count;
                if (table->item(row, 2)->text() == coords(chest, ", ") && count == 8)
                    west = row;
            }
            check(west >= 0 && diamonds == 20, "revised diamond stock");
            table->selectRow(west);
            table->scrollToItem(table->item(west, 0), QAbstractItemView::PositionAtCenter);
            save(d.grab(), "crews.png");
        });
}
