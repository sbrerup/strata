#include "editor.h"
#include "revisions.h"
#include "metadata.h"
#include "parts.h"
void revisionChecks(Editor &e) {
    auto check = [](bool pass, QString reason) {
        if (!pass)
            fail("Revision check failed · " + reason);
    };
    e.load(viaduct());
    auto &w = e.w;
    auto source = w.parts.first().source;
    e.setSelection(source);
    auto point = source.lo;
    auto bar = e.hotbar->items;
    e.v->target = V3(28.5, 15, 12);
    e.v->distance = 154.25f;
    e.v->yaw = 1.5f;
    e.v->pitch = .3f;
    e.apply("Note", [&] { pinReview(w, {point, point}, "Keep west pier"); });
    QString id;
    e.apply("Approve", [&] { id = checkpoint(e, "Bridge concept", true); });
    check(approvedRevision(w) == id && !id.isEmpty(), "approved revision captured");
    auto saved = projectBytes(w);
    e.load(loadProjectBytes(saved));
    e.hotbar->items[0] = block("gold_block");
    recallView(e, id);
    check(e.hotbar->items == bar && e.v->target == V3(28.5, 15, 12) && e.v->distance == 154.25f &&
              e.v->yaw == 1.5f && w.selection == source,
          "portable camera, selection and palette");
    e.move({0, 55, 0});
    auto pins = reviewPins(w);
    check(pins.size() == 1 && pins.first().first.lo == point + Pos(0, 55, 0), "pinned review follows part");
    auto approved = approvedDesign(w);
    check(approved && !approved->extensions.contains("History"), "nonrecursive archives");
    auto changes = compareDesigns(*approved, w);
    check(changes.parts && changes.added && changes.removed == changes.added, "revision difference");
    e.apply("Restore", [&] { restoreCheckpoint(e, id); });
    check(!compareDesigns(*approved, w).added && w.parts == approved->parts, "restore exact source");
    w.undo();
    check(compareDesigns(*approved, w).added == changes.added, "undo restore");
    w.undo(true);
    check(!compareDesigns(*approved, w).added, "redo restore");
    auto edits = metadata::snapshot(w);
    edits.intent.mark({{10, 50, 20}, {10, 50, 24}}, true);
    check(compareDesigns(w, edits).changedIntent == 5, "air instructions in revision review");
    bool seen = false;
    QTimer::singleShot(0, &e, [&] {
        if (auto d = qobject_cast<QDialog *>(QApplication::activeModalWidget())) {
            auto field = d->findChild<QLineEdit *>("revisionName");
            auto list = d->findChild<QListWidget *>("revisionList");
            if (field && list) {
                field->setText("Review two");
                for (auto btn : d->findChildren<QPushButton *>())
                    if (btn->text() == "Checkpoint") {
                        btn->click();
                        break;
                    }
                seen = list->count() == 2;
            }
            d->reject();
        }
    });
    showRevisions(e);
    check(seen && approvedRevision(w) == id, "checkpoint leaves approval immutable");
    auto linked = metadata::snapshot(w);
    auto noteArea = linked.parts[0].occurrence(3);
    pinReview(linked, noteArea, "Copy four");
    linked.parts[0].detach(0);
    moveParts(linked, noteArea, {0, 52, 0});
    auto pinsAfter = reviewPins(loadProjectBytes(projectBytes(linked)));
    check(pinsAfter.contains({Box(noteArea.lo + Pos(0, 52, 0), noteArea.hi + Pos(0, 52, 0)), "Copy four"}),
          "pinned copy survives detaching an earlier sibling");
    e.load({});
}
