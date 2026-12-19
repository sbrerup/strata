#include "editor.h"
#include "details.h"
#include "detailpanel.h"
#include <QTest>

void inspectorChecks(Editor &e) {
    auto verify = [](bool pass, QString name) {
        if (!pass)
            fail("Inspector · " + name);
    };
    auto &w = e.w;
    auto v = e.v;
    auto panel = [&](auto fn, int object = -1, std::optional<Pos> at = {}) {
        QString problem;
        bool visited = false;
        QTimer timer;
        timer.setSingleShot(true);
        QObject::connect(&timer, &QTimer::timeout, [&] {
            auto d = qobject_cast<QDialog *>(QApplication::activeModalWidget());
            if (!d)
                return;
            visited = d->objectName() == "detailPanel";
            if (visited)
                try {
                    fn(*d);
                } catch (const std::exception &ex) {
                    problem = ex.what();
                }
            if (d->isVisible())
                d->reject();
        });
        timer.start(0);
        showDetailPanel(e, object, at);
        verify(visited && problem.isEmpty(), problem);
    };
    auto save = [](QDialog &d) { d.findChild<QPushButton *>("export")->click(); };
    e.load(loadFile(":/trials/shop.strata"));
    e.setSelection(Box({2, 60, 2}, {2, 60, 2}));
    panel([&](QDialog &d) {
        verify(d.findChild<QDoubleSpinBox *>("objectY")->value() == 61, "stand sits on surveyed floor");
        verify(v->detailSupport == Pos(2, 60, 2) && v->detailPreview.size() == Pos(1, 2, 1), "stand preview");
        d.findChild<QDoubleSpinBox *>("LeftArm0")->setValue(-45);
        save(d);
    });
    verify(w.entities.list.size() == 1 &&
               w.entities.list[0].at("Pose").at("LeftArm").list[0] == Tag::real(-45),
           "pose");
    e.setSelection({});
    panel([&](QDialog &d) {
        d.findChild<QTabWidget *>("detailTabs")->setCurrentIndex(2);
        d.findChild<QPushButton *>("analyzeLight")->click();
        auto summary = d.findChild<QLabel *>("lightSummary")->text();
        verify(summary.contains("181 of 181"), "floor lighting " + summary);
    });
    e.chooseTool(Tool::Detail);
    v->resize(720, 520);
    v->target = V3(2.5f, 61.5f, 2.5f);
    v->ortho = true;
    v->angle(0, 1.57079633f);
    v->distance = 10.f;
    v->layer(62, true); // Work inside the surveyed shop with the roof clipped.
    auto start = v->rect().center();
    auto dest = start + QPoint(qRound(v->height() / (10. * .68866)), 0);
    v->locate(start, false);
    verify(v->pickedObject(start) == 0, "object under pointer");
    QTest::mousePress(v, Qt::LeftButton, {}, start);
    verify(v->movingDetail == 0, "pick stand");
    v->dragDetail(dest);
    verify(v->detailPreview.lo == Pos(3, 61, 2) && v->detailIssue.isEmpty(), "drag preview");
    QTest::mouseRelease(v, Qt::LeftButton, {}, dest);
    verify(entityCell(w.entities.list[0]) == Pos(3, 61, 2), "drag stand");
    w.undo();
    verify(entityCell(w.entities.list[0]) == Pos(2, 61, 2), "undo stand move");
    e.load(World{});
    for (int x = 0; x < 3; ++x) {
        w.put({x, 0, 0}, block("stone"));
        w.put({x, 1, 0}, block("stone"));
    }
    for (int x = 0; x < 2; ++x)
        w.put({x, 2, 0}, block("oak_sign"));
    panel(
        [&](QDialog &d) {
            d.findChild<QLineEdit *>("front_text0")->setText("Market");
            d.findChild<QToolButton *>("front_textbold0")->setChecked(true);
            d.findChild<QComboBox *>("front_textink0")->setCurrentText("gold");
            auto diff = d.findChild<QPlainTextEdit *>("detailChanges")->toPlainText();
            verify(diff.contains("front_text") && diff.contains("Market") && diff.contains("gold") &&
                       !diff.contains("back_text"),
                   "only changed sign lines are shown");
            d.findChild<QPushButton *>("detailAdvance")->click();
            verify(d.isVisible() && d.findChild<QComboBox *>("detailBlock")->currentIndex() == 1,
                   "advance sign");
            d.findChild<QLineEdit *>("front_text0")->setText("Bakery");
            save(d);
        },
        -1, Pos(0, 2, 0));
    verify(w.tile({0, 2, 0}) && w.tile({1, 2, 0}), "sign tiles");
    auto &first = w.tile({0, 2, 0})->at("front_text").at("messages").list[0];
    verify(first.value("bold") && first.text("text") == "Market" && first.text("color") == "gold",
           "formatted sign");
    for (int i = 0; i < 3; i++) {
        Pos p(i, 1, 1);
        e.setSelection(Box(p, p));
        panel([&](QDialog &d) {
            auto box = d.findChild<QComboBox *>("detailObject");
            box->setCurrentIndex(box->findData(-5 - i));
            d.findChild<QComboBox *>("wallFacing")->setCurrentIndex(0);
            if (i == 2)
                d.findChild<QComboBox *>("artVariant")->setCurrentText("kebab");
            else
                d.findChild<QLineEdit *>("frameItem")->setText("apple");
            save(d);
        });
        verify(int(w.entities.list.size()) == i + 1 && entitySupport(w.entities.list.back()) == Pos(i, 1, 0),
               "wall attachment");
    }
    QTemporaryDir tmp;
    auto output = qEnvironmentVariable("STRATA_SHOP_FIXTURES");
    QDir dir(output.isEmpty() ? tmp.path() : output);
    for (QString ext : {"bp", "litematic", "strata"}) {
        auto file = dir.filePath("decor." + ext);
        writeFile(w, file, deliveryBounds(w));
        auto imported = loadFile(file);
        verify(imported.entities.list.size() == 3 && imported.tile({0, 2, 0}) &&
                   imported.tile({0, 2, 0})->at("front_text").at("messages").list[0] == first,
               "round trip " + ext);
    }
    e.load(World{});
}
