#include "reconcile.h"
#include "details.h"
#include "installed.h"
#include "editor.h"
#include "phases.h"
#include "metadata.h"
#include "revisions.h"
#include "site.h"

void reconciliationChecks(Editor &e) {
    auto check = [](bool pass, const char *label) {
        if (!pass)
            fail(QString("Reconciliation check failed: ") + label);
    };
    e.load(World{});
    auto &w = e.w;
    auto stone = block("stone"), planks = block("oak_planks"), alternate = block("spruce_planks"),
         dirt = block("dirt");
    auto at = [](int x) { return Pos(x, 61, -2); };
    World original;
    original.title = "Survival base";
    for (int x = 0; x < 8; ++x)
        original.put(at(x) - Pos(0, 1, 0), dirt);
    original.put(at(3), stone);
    original.put(at(5), dirt);
    Pos anchor = original.bounds().lo;
    attachSite(w, original, anchor);
    for (int i : {0, 1, 2, 3})
        w.put(at(i), i == 2 ? planks : stone);
    w.intent.mark({at(5), at(5)}, true);
    w.begin("Approval");
    auto initial = checkpoint(e, "Initial base", true);
    w.commit();
    auto oldTerrain = w.extensions.value("Survey");
    auto live = metadata::snapshot(original);
    live.title = "Mid-build";
    live.put(at(0), stone);
    live.put(at(2), alternate);
    live.put(at(3), 0);
    live.put(at(4), block("glass"));
    w.begin("Import progress");
    auto incoming = recordSurvey(w, live, anchor);
    w.commit();
    auto read = reconcileSite(w);
    check(read.counts == std::array<qint64, 5>{1, 2, 1, 1, 1} && read.approved && read.work == 2,
          "all five statuses");
    for (int i = 0; i < 5; ++i)
        check(read.cells.at(i).pos == at(i) && int(read.cells.at(i).status) == i, "status coordinate");
    auto pending = remainingWork(w);
    check(pending.count == 1 && pending.get(at(1)) == stone && pending.intent.clears(at(5)) &&
              !pending.get(at(3)),
          "exclude unresolved conflicts, substitutions and new construction");

    w.begin("Protect path");
    protectSite(w, {at(2), at(2)}, true);
    auto locked = reconcileSite(w);
    check(locked.cells[2].status == Completion::Conflict && locked.cells[2].protectedCell,
          "protection takes precedence");
    bool refused = false;
    try {
        resolveSite(w, locked, {2}, Decision::Repair);
    } catch (const std::exception &) {
        refused = true;
    }
    check(refused, "protected change cannot be issued");
    w.cancel();

    bool reviewed = false;
    QTimer::singleShot(0, [&] {
        auto dialog = qobject_cast<QDialog *>(QApplication::activeModalWidget());
        if (!dialog || dialog->objectName() != "reconcileDialog") {
            if (dialog)
                dialog->reject();
            return;
        }
        auto list = dialog->findChild<QTableWidget *>("siteDifferences");
        for (int i = 0; i < list->rowCount(); ++i)
            if (list->item(i, 0)->text().contains("Conflict")) {
                list->selectRow(i);
                auto repair = dialog->findChild<QPushButton *>("scheduleRepair");
                reviewed = repair->isEnabled();
                repair->click();
                break;
            }
        dialog->accept();
    });
    showReconciliation(e);
    check(reviewed && reconcileSite(w).work == 3, "schedule missing support through the dialog");
    w.begin("Accept facade and adopt extension");
    resolveSite(w, read, {2, 4}, Decision::Adopt);
    w.commit();
    check(w.get(at(2)) == alternate && w.get(at(4)) == block("glass"), "accept site changes into draft");
    refused = false;
    try {
        issueWork(w);
    } catch (const std::exception &) {
        refused = true;
    }
    check(refused, "no issue before approval");
    w.begin("Approve updated base");
    auto approval = checkpoint(e, "Updated base", true);
    w.commit();
    auto first = checkpointDesign(w, initial);
    check(first && first->get(at(2)) == planks && !first->get(at(4)) && approval != initial,
          "original approval unchanged");
    w.begin("Issue");
    auto id = issueWork(w);
    check(issueWork(w) == id, "same package is not duplicated");
    w.commit();
    auto restored = loadProjectBytes(projectBytes(w));
    auto &archive = restored.extensions["Reconciliation"];
    auto &record = archive.at("Packages").at(id);
    check(record.text("Survey") == incoming && record.text("Approval") == approval,
          "package linked to immutable inputs");
    auto delta = loadProjectBytes(record.at("Data").bytes);
    check(delta.count == 2 && clearCount(delta, deliveryBounds(delta)) == 1 && delta.get(at(3)) == stone,
          "only unbuilt wing, missing support and excavation");
    Pattern p;
    auto area = deliveryBounds(delta);
    p.copy(delta, area);
    auto finished = metadata::snapshot(live);
    p.stamp(finished, area.lo);
    for (int x = 0; x < 8; ++x) {
        check(finished.get(at(x) - Pos(0, 1, 0)) == dirt, "undisturbed ground");
        check(finished.get(at(x)) == w.get(at(x)), "work matches all proposed cells");
    }
    recordSurvey(restored, finished, anchor);
    auto verified = reconcileSite(restored);
    check(verified.work == 0 && verified.counts == std::array<qint64, 5>{6, 0, 0, 0, 0},
          "no remaining work on reimport");
    agreeSurvey(restored);
    finished.put(at(1), 0);
    recordSurvey(restored, finished, anchor);
    auto maintenance = reconcileSite(restored);
    check(maintenance.counts[3] == 1 && !maintenance.work, "loss after agreement becomes a conflict");
    check(restored.extensions.value("Survey") == oldTerrain && !live.get(at(3)) &&
              original.get(at(3)) == stone &&
              loadProjectBytes(archive.at("Surveys").at(incoming).at("Data").bytes).get(at(5)) == dirt,
          "baseline and imported snapshots unchanged");
    e.load(World{});
    World floor;
    auto stoneBase = block("stone_bricks");
    for (int x = 0; x <= 6; ++x)
        floor.put({x, 0, 0}, stoneBase);
    floor.put({4, 1, 0}, dirt);
    const Pos offset(-20, 63, 42);
    attachSite(w, floor, offset);
    Tag stand;
    stand["id"] = QString("minecraft:armor_stand");
    stand["Pos"] = Tag::array(6);
    stand["Pos"].list = {Tag::dbl(-17.5), Tag::dbl(64), Tag::dbl(42.5)};
    stand["UUID"] = Tag::scalar(11);
    stand["UUID"].bytes = QUuid::createUuid().toRfc4122();
    w.entities.list.push_back(stand);
    w.put(offset + Pos(1, 1, 0), stone);
    w.intent.mark({offset + Pos(4, 1, 0), offset + Pos(4, 1, 0)}, true);
    w.begin("Furnished base");
    auto reference = checkpoint(e, "Furnished base", true);
    recordSurvey(w, floor, offset);
    w.commit();
    auto package = remainingWork(w);
    check(package.count == 1 && package.entities.list.size() == 1 &&
              clearCount(package, deliveryBounds(package)) == 1,
          "site offset and safe furniture addition");
    auto crew = auditPhases(w, PhasePlan{{BuildPhase{"Floor", "Crew A", {}}}});
    check(crewInventory(crew).contains(reference.toUtf8()), "crew inventory carries source revision");
    auto staffed = loadProjectBytes(projectBytes(w));
    PhasePlan plan{{BuildPhase{"Floor", "Masons", {deliveryBounds(w)}, PhaseScope::Blocks}}};
    setPhases(staffed, plan);
    refused = false;
    try {
        issueWork(staffed);
    } catch (const std::exception &) {
        refused = true;
    }
    check(refused, "an assigned block plan cannot hide missing furnishing assignments");
    plan.rows.append(BuildPhase{"Fit out", "Decorators", {}, PhaseScope::Furnishings});
    setPhases(staffed, plan);
    auto issued = issueWork(staffed);
    auto issuedData = staffed.extensions.value("Reconciliation").at("Packages").at(issued).at("Data").bytes;
    auto assigned = loadProjectBytes(issuedData);
    auto csv = workInventory(assigned);
    check(
        readPhases(assigned) == plan && csv.contains("\"Decorators\",\"Object\",\"minecraft:armor_stand\"") &&
            csv.contains("\"Masons\",Action,\"Remove existing block\",1") && csv.contains(reference.toUtf8()),
        "the archived plan carries the right crews for objects, placements and removals");
    QTemporaryDir tmp;
    QDir out(qEnvironmentVariable("STRATA_INTENT_FIXTURES", tmp.path()));
    for (QString ext : {".bp", ".litematic"}) {
        auto path = out.filePath("progress" + ext);
        writeFile(package, path, deliveryBounds(package));
        auto imported = loadFile(path);
        check(imported.entities == package.entities && imported.count == 1 &&
                  imported.get(offset + Pos(1, 1, 0)) == stone &&
                  imported.intent.clears(offset + Pos(4, 1, 0)),
              "placed, removed and furnished cells reopen at correct world coordinates");
        World copy = metadata::snapshot(siteContext(w)->terrain);
        Pattern update;
        auto area = deliveryBounds(imported);
        update.copy(imported, area);
        update.stamp(copy, area.lo);
        auto proposal = metadata::snapshot(w);
        recordSurvey(proposal, copy, offset);
        auto verified = reconcileSite(proposal);
        check(verified.work == 0 && verified.counts[0] == 3 && copy.entities.list.size() == 1 &&
                  copy.entities.list.front().at("UUID") != stand.at("UUID"),
              "mod paste with renewed UUID has no duplicate work");
        copy.entities.list.front()["Small"] = Tag::scalar(1, 1);
        recordSurvey(proposal, copy, offset);
        auto detail = reconcileSite(proposal);
        check(detail.counts[2] == 1 && !detail.work,
              "existing furniture cannot be duplicated by a corrective package");
        auto objects = package;
        objects.chunks.clear();
        objects.count = 0;
        objects.intent = {};
        path = out.filePath("furniture" + ext);
        writeFile(objects, path, deliveryBounds(objects));
        auto furniture = loadFile(path);
        check(!furniture.count && furniture.intent.empty() && furniture.entities == objects.entities,
              "entity-only delivery cannot clear the site");
    }
    e.load(World{});
    World foundation;
    foundation.put({}, stone);
    attachSite(w, foundation, {});
    w.intent.mark({{}, {}}, true);
    auto withLamp = metadata::snapshot(foundation);
    withLamp.put({0, 1, 0}, block("lantern"));
    checkpoint(e, "Excavation", true);
    recordSurvey(w, withLamp, {});
    refused = false;
    try {
        remainingWork(w);
    } catch (const std::exception &) {
        refused = true;
    }
    check(refused, "incoming survey lamp prevents issuing its floor removal");

    e.load(World{});
    attachSite(w, foundation, {});
    Pos built(0, 1, 0);
    w.put(built, planks);
    checkpoint(e, "Built deck", true);
    auto deck = metadata::snapshot(foundation);
    deck.put(built, planks);
    recordSurvey(w, deck, {});
    agreeSurvey(w);
    e.setSelection(Box(built, built));
    e.selectionOp(2);
    check(!w.get(built) && !w.intent.clears(built), "deleting draft does not implicitly excavate");
    checkpoint(e, "Withdraw deck", true);
    recordSurvey(w, deck, {});
    auto withdrawal = reconcileSite(w);
    check(withdrawal.approved && !withdrawal.work && withdrawal.counts[3] == 1 &&
              withdrawal.cells.front().withdrawn && remainingWork(w).intent.empty(),
          "a withdrawn completed block requires explicit review");
    auto keep = loadProjectBytes(projectBytes(w));
    resolveSite(keep, reconcileSite(keep), {0}, Decision::Preserve);
    agreeSurvey(keep);
    recordSurvey(keep, deck, {});
    check(reconcileSite(keep).cells.empty() && !keep.intent.clears(built), "keep as context persists");
    bool offered = false;
    QTimer::singleShot(0, [&] {
        auto dialog = qobject_cast<QDialog *>(QApplication::activeModalWidget());
        if (!dialog)
            return;
        auto list = dialog->findChild<QTableWidget *>("siteDifferences");
        auto clear = dialog->findChild<QPushButton *>("markRemoval");
        auto preserve = dialog->findChild<QPushButton *>("keepAsContext");
        if (list && clear && preserve && list->rowCount() == 1) {
            list->selectRow(0);
            offered =
                clear->isEnabled() && preserve->isEnabled() && list->item(0, 4)->text().contains("Withdrawn");
            clear->click();
        }
        dialog->accept();
    });
    showReconciliation(e);
    check(offered && !reconcileSite(w).approved && w.intent.clears(built), "removal requires a new approval");
    checkpoint(e, "Remove deck", true);
    auto removal = remainingWork(w);
    check(!removal.count && removal.intent.clears(built) && clearCount(removal, deliveryBounds(removal)) == 1,
          "only explicitly approved removal is issued");

    // Install once, then start each client change order from the same accepted survey.
    auto fails = [](auto fn) {
        try {
            fn();
            return false;
        } catch (const std::exception &) {
            return true;
        }
    };
    auto renew = [](Tag &o) {
        o["UUID"] = Tag::scalar(11);
        o["UUID"].bytes = QUuid::createUuid().toRfc4122();
    };
    e.load(World{});
    World shop;
    for (int x = 0; x < 8; ++x)
        shop.put({x, 0, 0}, stone);
    auto neighbor = stand;
    neighbor["Pos"].list = {Tag::dbl(6.5), Tag::dbl(1), Tag::dbl(.5)};
    neighbor["equipment"]["head"]["id"] = QString("minecraft:iron_helmet");
    shop.entities.list.push_back(neighbor);
    attachSite(w, shop, {});
    auto sign = stand;
    renew(sign);
    sign["id"] = QString("minecraft:text_display");
    sign["Pos"].list = {Tag::dbl(2.5), Tag::dbl(1), Tag::dbl(.5)};
    sign["Rotation"] = Tag::array(5);
    sign["Rotation"].list = {Tag::real(90), Tag::real(0)};
    sign["text"] = QString("Market");
    w.entities.list.push_back(sign);
    checkpoint(e, "Market", true);
    recordSurvey(w, shop, {});
    World installed = metadata::snapshot(shop);
    stampEntities(installed, remainingWork(w).entities, {});
    Survey surveyView;
    surveyView.terrain = installed;
    check(retainedSurveyEntities(w, surveyView).list == shop.entities.list,
          "survey rendering hides an exact installed match with regenerated UUID");
    recordSurvey(w, installed, {});
    agreeSurvey(w);
    auto baseline = projectBytes(w);
    check(hasInstalledObjects(w) && reconcileSite(w).changes.empty(), "installation survives agreement");
    for (QString name : {"delete", "rename", "move"}) {
        e.load(loadProjectBytes(baseline));
        if (name == "delete")
            w.entities.list.clear();
        else if (name == "rename")
            w.entities.list[0]["text"] = QString("Bakery");
        else
            w.entities.list[0]["Pos"].list[0] = Tag::dbl(4.5);
        check(reconcileSite(w).changes.size() == 1 && fails([&] { agreeSurvey(w); }),
              "unchanged agreed site cannot approve the next change");
        checkpoint(e, name, true);
        auto current = metadata::snapshot(installed);
        for (auto &obj : current.entities.list)
            renew(obj);
        recordSurvey(w, current, {});
        auto review = reconcileSite(w);
        auto choice = name == "delete" ? Decision::Clear : Decision::Repair;
        check(review.changes.size() == 1 && review.cells.size() == 1 && !review.work &&
                  remainingWork(w).entities.list.empty() && fails([&] { correctedSurveyCopy(w); }) &&
                  fails([&] { agreeSurvey(w); }),
              "correction cannot be signed off or issued as a duplicate placement");
        check(review.changes[0].instructions().contains("Market") &&
                  review.changes[0].instructions().contains("Rotation=[90") &&
                  (name != "rename" || review.changes[0].instructions().contains("Bakery")) &&
                  (name != "move" || review.changes[0].instructions().contains("4.5")),
              "correction shows position, orientation and both texts");
        if (name == "move") {
            bool shown = false;
            QTimer::singleShot(0, [&] {
                auto dialog = qobject_cast<QDialog *>(QApplication::activeModalWidget());
                if (!dialog)
                    return;
                auto list = dialog->findChild<QTableWidget *>("siteDifferences");
                auto copy = dialog->findChild<QPushButton *>("correctedCopy");
                auto agree = dialog->findChild<QPushButton *>("agreeBaseline");
                auto action = dialog->findChild<QPushButton *>("scheduleRepair");
                auto details = dialog->findChild<QPlainTextEdit *>("changeDetails");
                if (list && copy && agree && action && details && list->rowCount() == 1) {
                    list->selectRow(0);
                    shown = action->isEnabled() && !copy->isEnabled() && !agree->isEnabled() &&
                            details->toPlainText().contains("Market") &&
                            details->toPlainText().contains("4.5");
                }
                dialog->accept();
            });
            showReconciliation(e);
            check(shown, "dialog shows corrected coordinates and blocks unconfirmed action");
            auto anonymous = loadProjectBytes(projectBytes(w));
            anonymous.entities.list.front().fields.erase("UUID");
            auto match = reconcileSite(anonymous);
            check(match.changes.size() == 1 && !match.changes.first().removal() && !match.work,
                  "position-independent matching when design UUID is missing");
            auto blocked = loadProjectBytes(projectBytes(w));
            protectSite(blocked, {{4, 1, 0}, {4, 1, 0}}, true);
            check(fails([&] { resolveSite(blocked, reconcileSite(blocked), {0}, choice); }),
                  "protected destination blocks a move");
            auto duplicate = metadata::snapshot(current);
            stampEntities(duplicate, w.entities, {});
            auto conflict = loadProjectBytes(projectBytes(w));
            recordSurvey(conflict, duplicate, {});
            auto duplicates = reconcileSite(conflict);
            check(duplicates.changes.size() == 1 && duplicates.changes[0].ambiguous &&
                      duplicates.changes[0].removal() && !duplicates.work &&
                      fails([&] { agreeSurvey(conflict); }),
                  "old and new objects in the same survey block sign-off");
            resolveSite(conflict, duplicates, {0}, Decision::Clear);
            auto fresh = correctedSurveyCopy(conflict);
            check(fresh.entities.list.size() == 2 &&
                      fresh.entities.list.back() == duplicate.entities.list.back(),
                  "confirmed duplicate removal preserves the right occurrence");
            auto offsetSite = metadata::snapshot(current);
            offsetSite.entities.list.back()["Pos"].list.front() = Tag::dbl(3.5);
            recordSurvey(conflict, offsetSite, {});
            auto partial = reconcileSite(conflict);
            check(partial.changes.size() == 1 && partial.changes.first().ambiguous &&
                      !partial.changes.first().removal() && !partial.work &&
                      remainingWork(conflict).entities.list.empty(),
                  "a partial move with renewed UUID cannot trigger an extra paste");
        }
        resolveSite(w, review, {0}, choice);
        check(fails([&] { agreeSurvey(w); }), "confirmation still requires a return survey");
        auto reopened = loadProjectBytes(projectBytes(w));
        auto corrected = correctedSurveyCopy(reopened);
        auto stale = loadProjectBytes(projectBytes(reopened));
        recordSurvey(stale, current, {});
        check(fails([&] { correctedSurveyCopy(stale); }), "confirmation applies to one immutable snapshot");
        check(corrected.entities.list.size() == (name == "delete" ? 1 : 2) &&
                  corrected.entities.list[0] == current.entities.list[0] &&
                  reconcileSite(reopened).incoming.entities == current.entities,
              "only the installed object changes on a separate copy");
        for (QString ext : {".bp", ".litematic"}) {
            auto path = out.filePath("market-" + name + ext);
            writeFile(corrected, path, deliveryBounds(corrected));
            auto delivered = loadFile(path);
            check(delivered.count == 8 && objectKey(delivered.entities) == objectKey(corrected.entities),
                  "corrected survey survives a mod file round trip");
            auto job = loadProjectBytes(projectBytes(reopened));
            for (int i = 0; i < 2; ++i) {
                for (auto &obj : delivered.entities.list)
                    renew(obj);
                recordSurvey(job, delivered, {});
                auto result = reconcileSite(job);
                check(!result.work && result.changes.empty() &&
                          result.counts[0] == (name == "delete" ? 0 : 1) &&
                          remainingWork(job).entities.list.empty(),
                      "two independent return surveys generate no repeat work");
                agreeSurvey(job);
            }
        }
    }

    // Two displays share one attachment. A regenerated UUID cannot turn
    // the site owner's original display into a proposed change.
    e.load(World{});
    auto other = sign;
    other["text"] = QString("Town map");
    renew(other);
    auto shared = metadata::snapshot(shop);
    shared.entities.list.push_back(other);
    attachSite(w, shared, {});
    w.entities.list.push_back(sign);
    checkpoint(e, "Shared display", true);
    stampEntities(shared, w.entities, {});
    recordSurvey(w, shared, {});
    agreeSurvey(w);
    w.entities.list.front()["text"] = QString("Bakery");
    checkpoint(e, "Shared site revision", true);
    std::swap(shared.entities.list[1], shared.entities.list[2]);
    for (auto &obj : shared.entities.list)
        renew(obj);
    recordSurvey(w, shared, {});
    auto sharedReview = reconcileSite(w);
    check(sharedReview.changes.size() == 1 && sharedReview.changes.first().index == 1,
          "only the installed object is claimed on a shared cell");
    resolveSite(w, sharedReview, {0}, Decision::Repair);
    auto sharedCopy = correctedSurveyCopy(w);
    check(sharedCopy.entities.list[1].text("text") == "Bakery" &&
              sharedCopy.entities.list[2] == shared.entities.list[2],
          "replacement preserves an unrelated display at the exact same position");
    recordSurvey(w, sharedCopy, {});
    agreeSurvey(w);

    Tag stock;
    auto &items = stock["Items"] = Tag::array();
    Tag diamond;
    diamond["id"] = QString("minecraft:diamond");
    diamond["count"] = 8;
    items.list.push_back(diamond);
    check(describeDetail(stock).contains("count=8") && describeDetail(stock).contains("diamond") &&
              describeDetail(neighbor).contains("head=id=minecraft:iron_helmet"),
          "equipment and inventory fields shown in the construction review");
    e.load(World{});
}
