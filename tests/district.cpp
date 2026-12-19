#include "district.h"
#include "editor.h"
#include "site.h"
#include "planning.h"
#include "metadata.h"
#include "reconcile.h"
#include "revisions.h"

void districtChecks(Editor &e) {
    auto check = [](bool pass, QString message) {
        if (!pass)
            fail("Waterfront check failed · " + message);
    };
    auto edit = [&](auto fn) {
        QTimer timer;
        bool seen = false;
        QString error;
        QObject::connect(&timer, &QTimer::timeout, [&] {
            auto d = qobject_cast<QDialog *>(QApplication::activeModalWidget());
            if (!d)
                return;
            if (auto box = qobject_cast<QMessageBox *>(d); box && box->objectName() == "siteReview") {
                for (auto b : box->buttons())
                    if (b->text() == "Apply to proposal") {
                        b->click();
                        return;
                    }
            }
            seen = d->objectName() == "districtDialog";
            if (seen)
                try {
                    fn(*d);
                } catch (const std::exception &ex) {
                    error = ex.what();
                }
            if (d->isVisible())
                d->reject();
        });
        timer.start(1);
        showDistrict(e);
        check(seen && error.isEmpty(), error);
    };
    auto button = [](QDialog &d, QString name) { return d.findChild<QPushButton *>("district" + name); };
    auto summary = [](QDialog &d) { return d.findChild<QLabel *>("districtSummary")->text(); };
    auto set = [](QDialog &d, QString name, int value) {
        d.findChild<QSpinBox *>("district" + name)->setValue(value);
    };
    auto review = [&](QDialog &d) { button(d, "Preview")->click(); };
    auto submit = [&](QDialog &d) {
        auto apply = button(d, "Apply");
        check(apply->isEnabled(), summary(d));
        apply->click();
    };
    auto table = [](QDialog &d) { return d.findChild<QTableWidget *>("districtTable"); };
    e.load(World{});
    e.v->resetPlanes();
    auto &w = e.w;
    w.title = "Original waterfront";
    w.description = "Forty houses on four terraces. Open Waterfront district to revise the quay, street, "
                    "floors and roofs. The west gatehouse is protected.";
    edit([&](QDialog &d) {
        check(table(d)->rowCount() == 52 && summary(d).contains("40 buildings"), summary(d));
        submit(d);
    });
    const Pos entry(5, 1, 5), raised(5, 4, 7), detail(20, 0, -1);
    auto door = block("spruce_door[facing=north,half=lower]");
    check(w.get(entry) == door && w.count > 40000, "initial city and entrance");
    auto report = checkBuild(w, w.bounds());
    check(!report.count, report.count
                             ? report.issues.front().reason + " at " + coords(report.issues.front().pos)
                             : "district checks");
    auto original = w.count;
    Map<Id> landmark;
    Box gate({-15, -4, -4}, {-9, 10, 4});
    gate.each([&](Pos p) { landmark[p] = w.get(p); });
    check(w.get({-12, 5, 0}) && !w.get({-12, 2, 0}), "historic gate and passage");
    e.load(loadProjectBytes(projectBytes(w)));
    auto built = metadata::snapshot(w);
    attachSite(w, built, built.bounds().lo);
    protectSite(w, gate, true);
    auto trialRoot = qEnvironmentVariable("STRATA_TRIAL_KIT");
    if (!trialRoot.isEmpty()) {
        QDir kit(trialRoot);
        check(kit.isAbsolute() && kit.exists(), "STRATA_TRIAL_KIT must be an existing absolute folder");
        w.begin("Original waterfront");
        e.v->fit(false);
        checkpoint(e, "Original waterfront", true);
        auto file = kit.filePath("waterfront.strata");
        writeFile(w, file, w.bounds());
        auto opened = loadFile(file);
        check(approvedDesign(opened).has_value() && isProtected(siteContext(opened).get(), gate.lo) &&
                  siteContext(opened)->terrain.count == built.count,
              "approved starting district and protected survey");
        w.cancel();
        for (QString suffix : {"bp", "litematic"}) {
            auto path = kit.filePath("waterfront-site." + suffix);
            writeFile(built, path, built.bounds());
            auto physical = loadFile(path);
            auto shift = deliveryBounds(physical).lo - built.bounds().lo;
            check(physical.count == built.count, "starting site count");
            built.visit(built.bounds(), [&](Pos p, Id id) {
                if (resolvedState(physical.get(p + shift)) != resolvedState(id))
                    fail("Waterfront site export differs at " + coords(p));
            });
        }
    }
    // Exercise both the project a builder receives and the variant with an extra
    // protected foundation. The latter is not the published timing brief.
    auto starter = projectBytes(w);
    for (bool brief : {true, false}) {
        if (brief) {
            e.load(loadFile(":/trials/waterfront.strata"));
            auto survey = siteContext(w);
            check(survey && isProtected(survey.get(), gate.lo) && w.count == original, "published site");
            built = metadata::snapshot(survey->terrain);
            w.selection.reset();
        } else {
            e.load(loadProjectBytes(starter));
            built = metadata::snapshot(siteContext(w)->terrain);
            w.selection = Box(detail, detail);
        }
        auto keep = w.get(detail);
        QString previewCounts;
        edit([&](QDialog &d) {
            set(d, "Raise", 3);
            set(d, "Width", 9);
            set(d, "Floors", 3);
            d.findChild<QComboBox *>("districtRoof")->setCurrentIndex(1);
            if (!brief)
                d.findChild<QCheckBox *>("districtProtect")->click();
            check(!button(d, "Apply")->isEnabled(), "stale review cannot be accepted");
            review(d);
            check(table(d)->rowCount() == 52 && summary(d).contains("12 crossings"), summary(d));
            for (int i = 0; i < 52; ++i) {
                check(table(d)->item(i, 4)->text() == "Clear", "access at every crossing and entrance");
                check(table(d)->item(i, 3)->text().toInt() > 0, "impact count at every plot and crossing");
                check(table(d)->item(i, 5) && table(d)->item(i, 5)->text() == (i >= 12 ? "Reachable" : "—"),
                      "route through every house to highest occupied floor");
                if (i >= 12)
                    check(table(d)->item(i, 2)->text().contains("→"), "changed threshold coordinates");
            }
            previewCounts = summary(d);
            submit(d);
        });
        auto revised = w.count;
        qint64 removed = 0, altered = 0;
        built.visit(built.bounds(), [&](Pos p, Id id) {
            removed += !w.get(p);
            altered += w.get(p) != id;
        });
        check(previewCounts.contains(QString("%1 edits").arg(altered + revised - original + removed)) &&
                  previewCounts.contains(QString("%1 excavation").arg(removed)),
              "preview agrees with block differences");
        check(w.get(raised) == door && w.get(entry) != door &&
                  w.get({2, 16, 7}) == block("brick_stairs[facing=east]"),
              "quay, street, floors and roof revision");
        if (!brief)
            check(w.get(detail) == keep, "explicit landmark remains untouched");
        for (const auto &[p, id] : landmark)
            check(w.get(p) == id, "historic gatehouse preserved");
        w.undo();
        check(w.count == original && w.get(entry) == door, "undo waterfront");
        w.undo(true);
        check(w.count == revised && w.get(raised) == door, "redo waterfront");
        e.load(loadProjectBytes(projectBytes(w)));
        w.begin("Review delivery");
        checkpoint(e, "Quay revision", true);
        recordSurvey(w, built, built.bounds().lo);
        w.commit();
        auto delta = remainingWork(w);
        auto area = deliveryBounds(delta);
        check(delta.count == (brief ? 79880 : 79877) && clearCount(delta, area) == (brief ? 37031 : 37036) &&
                  revised == (brief ? 120143 : 120138),
              "case-specific change and design counts");
        if (brief)
            check(previewCounts.contains("32509 new grading cells") && siteChanges(w, area).fill == 23376,
                  "grading and new earth-material cells are different quantities");
        if (auto directory = qEnvironmentVariable("STRATA_INTENT_FIXTURES"); !directory.isEmpty()) {
            QDir fixtures(directory);
            QString prefix = brief ? "waterfront-brief-" : "waterfront-";
            auto after = metadata::snapshot(w);
            after.intent = {};
            for (QString ext : {".bp", ".litematic"}) {
                writeFile(built, fixtures.filePath(prefix + "before" + ext), built.bounds());
                writeFile(after, fixtures.filePath(prefix + "after" + ext), after.bounds());
                writeFile(delta, fixtures.filePath(prefix + "delta" + ext), area);
            }
        }
        check(delta.count > 0 && clearCount(delta, area) > 0 && (brief || !delta.get(detail)),
              "placements and explicit removals");
        QTemporaryDir output;
        for (QString suffix : {"bp", "litematic"}) {
            auto file = output.filePath("waterfront." + suffix);
            writeFile(delta, file, area);
            auto imported = loadFile(file);
            Pattern patch;
            patch.copy(imported, deliveryBounds(imported));
            auto applied = metadata::snapshot(built);
            patch.stamp(applied, area.lo);
            check(applied.count == w.count, "exact applied block count");
            w.visit(w.bounds(), [&](Pos p, Id) {
                if (!metadata::sameCell(w, applied, p))
                    fail("District replay mismatch at " + coords(p));
            });
            for (const auto &[p, id] : landmark)
                check(applied.get(p) == id, "export preserves landmark");
            auto verified = metadata::snapshot(w);
            // A fresh survey contains only the resulting cells, not the instructions
            // and empty margins of the applied change package.
            applied.intent = {};
            recordSurvey(verified, applied, applied.bounds().lo);
            auto review = reconcileSite(verified);
            check(review.work == 0 && !review.counts[2] && !review.counts[3] && !review.counts[4],
                  "resurvey matches the revised district");
        }
    }
    edit([&](QDialog &d) {
        check(d.findChild<QSpinBox *>("districtRaise")->value() == 3 &&
                  d.findChild<QComboBox *>("districtLandmarks")->count() == 2,
              "reopened grade and landmark");
        set(d, "Limit", 1);
        review(d);
        check(!button(d, "Apply")->isEnabled() && summary(d).contains("exceeds"), "floor limit");
        set(d, "Limit", 4);
        table(d)->item(12, 0)->setCheckState(Qt::Unchecked);
        table(d)->setCurrentCell(13, 0);
        d.findChild<QComboBox *>("districtUse")->setCurrentIndex(1);
        set(d, "PlotSetback", 4);
        set(d, "PlotLimit", 2);
        review(d);
        check(!button(d, "Apply")->isEnabled() && summary(d).contains("A2"),
              "plot zoning height restriction");
        set(d, "PlotLimit", 3);
        review(d);
        check(summary(d).contains("39 buildings"), summary(d));
        submit(d);
    });
    check(!w.get(raised) && w.get(raised + Pos(0, 0, 3)) == block("oak_log"), "plot to planted courtyard");
    check(w.get({16, 4, 9}) == door && w.get({16, 6, 8}) == block("red_wool"),
          "shopfront setback and awning");
    e.load(World{});
    w.put({5, 1, 5}, block("gold_block"));
    edit([&](QDialog &d) {
        check(!button(d, "Apply")->isEnabled() && summary(d).contains("existing blocks"), "collision review");
        button(d, "Cancel")->click();
    });
    check(w.count == 1 && w.extensions.isEmpty(), "cancel leaves project unchanged");
    e.load(World{});
}
