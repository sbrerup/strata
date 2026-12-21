#include "editor.h"
#include "team.h"
#include "revisions.h"
#include "metadata.h"
void teamChecks(Editor &e) {
    auto check = [](bool pass, QString reason) {
        if (!pass)
            fail("Team check failed · " + reason);
    };
    QTemporaryDir shared;
    check(shared.isValid(), "shared scratch folder");
    World castle;
    Pos gate{0, 1, 0}, west{-5, 1, 0}, east{5, 1, 0};
    Box({-9, 0, -1}, {9, 0, 1}).each([&](Pos p) { castle.put(p, block("stone")); });
    castle.put(gate, block("oak_planks"));
    castle.parts.append({"Gatehouse", Box({-1, 0, -1}, {1, 4, 1}), {}});
    e.load(std::move(castle));
    QString base;
    e.apply("Castle approval", [&] { base = checkpoint(e, "Castle", true); });
    auto &local = e.w;
    auto peer = loadProjectBytes(projectBytes(local));
    shareDraft(e, shared.path(), "west");
    e.apply("West wing", [&] {
        local.put(west, block("stone_bricks"));
        local.put(gate, block("spruce_planks"));
        pinReview(local, Box(gate, gate), "Deepen the arch");
    });
    {
        // Windows cannot replace a draft while a peer reads it.
        QFile reader(e.draftPath);
        check(reader.open(QIODevice::ReadOnly), "open a shared draft");
        syncDraft(e);
        check(!e.draftPath.isEmpty(), "keep sharing while a peer reads");
    }
    syncDraft(e);
    auto branch = loadFile(e.draftPath);
    check(branch.get(west) == local.get(west), "publish local draft");
    peer.put(east, block("bricks"));
    peer.put(gate, block("dark_oak_planks"));
    peer.intent.mark({{6, 1, 0}, {6, 2, 0}}, true);
    pinReview(peer, {east, east}, "East wing complete");
    auto path = shared.filePath("east.draft.strata");
    writeFile(peer, path, deliveryBounds(peer));
    syncDraft(e);
    check(e.v->peerClashes.contains(gate) && e.v->peerCells.contains(east), "live peer preview");
    auto plan = mergeDrafts(local, peer);
    check(plan.conflicts.size() == 1 && plan.conflicts.first().position == gate && !local.get(east),
          "unresolved gate");
    auto keep = mergeDrafts(local, peer, {{plan.conflicts.first().key, false}});
    check(keep.conflicts.isEmpty() && keep.result.get(gate) == local.get(gate) &&
              keep.result.get(east) == peer.get(east),
          "choose local gate");
    int steps = 0;
    QTimer driver;
    QObject::connect(&driver, &QTimer::timeout, [&] {
        auto d = qobject_cast<QDialog *>(QApplication::activeModalWidget());
        if (!d)
            return;
        if (!steps && d->objectName() == "teamDialog") {
            ++steps;
            d->findChild<QListWidget *>()->setCurrentRow(0);
            d->done(3);
        } else if (steps == 1 && d->objectName() == "mergeDialog") {
            auto table = d->findChild<QTableWidget *>("mergeTable");
            auto apply = d->findChild<QPushButton *>("mergeApply");
            if (apply->isEnabled() || table->rowCount() != 1) {
                d->reject();
                return;
            }
            qobject_cast<QComboBox *>(table->cellWidget(0, 3))->setCurrentIndex(2);
            if (!apply->isEnabled()) {
                d->reject();
                return;
            }
            ++steps;
            apply->click();
        } else
            d->reject();
    });
    driver.start(1);
    showTeam(e);
    driver.stop();
    check(steps == 2 && local.get(gate) == peer.get(gate) && local.get(west) == branch.get(west) &&
              local.get(east) == peer.get(east),
          "shared gate resolved in editor");
    check(reviewPins(local).size() == 2 && local.intent.clears({6, 2, 0}),
          "notes and placement instructions survive");
    check(approvedRevision(local) == base && !approvedDesign(local)->get(east), "immutable approval");
    local.undo();
    check(!local.get(east) && local.get(gate) == branch.get(gate), "undo merge");
    local.undo(true);
    e.apply("Approve merged", [&] { checkpoint(e, "Combined castle", true); });
    syncDraft(e);
    auto reopened = loadProjectBytes(projectBytes(local));
    auto approved = approvedDesign(reopened);
    check(e.draftPath.isEmpty() && approved && approved->get(west) && approved->get(east) &&
              approved->get(gate) == peer.get(gate) && reviewPins(*approved).size() == 2 &&
              !loadFile(path).get(west),
          "approved merged version and independent peer branch");
    check(!checkpointDesign(reopened, base)->get(east), "previous revision recoverable");
    {
        QTemporaryDir unplugged;
        shareDraft(e, unplugged.path(), "west");
        check(unplugged.remove(), "remove the shared folder");
        e.apply("Edit", [&] { local.put({0, 5, 0}, block("stone")); });
        syncDraft(e);
        check(!e.draftPath.isEmpty(), "allow a short interruption");
        for (int i = 0; i < 4; ++i)
            syncDraft(e);
        check(e.draftPath.isEmpty() && !e.peerTimer.isActive(), "stop sharing when the folder stays away");
    }
    e.load({});
}
