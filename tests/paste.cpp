#include "editor.h"
#include "planning.h"
#include "parts.h"
void pasteChecks(Editor &e) {
    auto check = [](bool pass, QString reason) {
        if (!pass)
            fail("Coordinate paste failed · " + reason);
    };
    auto data = viaduct();
    World scene;
    World survey;
    Box({25, 61, 6}, {35, 61, 6}).each([&](Pos p) { survey.put(p, block("dirt")); });
    attachSite(scene, survey, survey.bounds().lo);
    e.load(std::move(scene));
    auto v = e.v;
    v->clipboard.copy(data, selectionBounds(data), true);
    v->includeAir = false;
    v->includeParts = true;
    e.chooseTool(Tool::Paste);
    bool preview = false, confirmed = false;
    QTimer driver;
    QObject::connect(&driver, &QTimer::timeout, [&] {
        auto d = qobject_cast<QDialog *>(QApplication::activeModalWidget());
        if (!d)
            return;
        if (d->objectName() == "pasteAtDialog") {
            for (auto name : {"pasteX", "pasteY", "pasteZ"})
                d->findChild<QSpinBox *>(name)->setValue(QString(name) == "pasteY" ? 61 : 0);
            auto text = d->findChild<QLabel *>("pasteImpact")->text();
            preview = text.contains("2 overwrites") && text.contains("4 parts");
            d->accept();
            return;
        }
        if (auto box = qobject_cast<QMessageBox *>(d); box && box->objectName() == "siteReview")
            for (auto b : box->buttons())
                if (b->text() == "Apply to proposal") {
                    confirmed = true;
                    b->click();
                    return;
                }
        d->reject();
    });
    driver.start(1);
    e.pasteAt();
    driver.stop();
    check(preview && confirmed && e.w.count == 13344 && e.w.parts.size() == 4 &&
              e.w.selection->lo == Pos(0, 61, 0),
          "review overlaps before accepting");
    e.w.undo();
    check(!e.w.count && !e.w.parts.size(), "single undo for link, block and intent");
    e.load({});
    v->clipboard = {};
}
