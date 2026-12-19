#include "phases.h"
#include "editor.h"
#include <numeric>

void phaseChecks(Editor &e) {
    auto check = [](bool pass, const char *label) {
        if (!pass)
            fail(QString("Phase check failed: ") + label);
    };
    auto bridge = viaduct();
    auto spans = phasesFromParts(bridge);
    auto claims = auditPhases(bridge, spans);
    check(claims.duplicates == 4595 && !claims.gaps && !claims.ready(spans),
          "detect duplicate viaduct assignments");
    bool refused = false;
    try {
        crewInventory(claims);
    } catch (const std::exception &) {
        refused = true;
    }
    check(refused, "block unapproved duplicate claims in CSV");
    spans.prioritize = true;
    check(!crewInventory(auditPhases(bridge, spans)).isEmpty(), "approved crew order in CSV");
    check(claims.ready(spans) &&
              std::accumulate(claims.assigned.begin(), claims.assigned.end(), qint64(0)) == 13344,
          "one owner per cell");
    auto mill = sample();
    auto draft = phasesFromParts(mill);
    auto gaps = auditPhases(mill, draft);
    check(gaps.gaps == 3877 && !gaps.duplicates && gaps.gap.has_value(), "detect unassigned mill blocks");
    draft.rows.append(BuildPhase{"Complete mill", "Crew B", {}});
    check(auditPhases(mill, draft).ready(draft), "catch-all phase covers gaps");

    auto plan = splitPhases(bridge.bounds(), 0);
    auto report = auditPhases(bridge, plan);
    check(report.ready(plan) && report.crews.size() == 2 && !report.duplicates, "split into two crews");
    Quantities items, blocks, tasks;
    auto merge = [](Quantities &total, const Quantities &q) {
        for (auto [key, n] : q.asKeyValueRange())
            total[key] += n;
    };
    for (const auto &crew : report.crews) {
        merge(items, crew.inventory);
        merge(blocks, crew.blocks);
        merge(tasks, crew.actions);
    }
    auto all = planMaterials(bridge, bridge.bounds());
    check(all.inventory == items && all.blocks == blocks && all.actions == tasks, "inventory reconciliation");
    auto csv = crewInventory(report);
    check(csv.contains("Crew A") && csv.contains("Crew B") && csv.contains("minecraft:cut_sandstone"),
          "crew CSV");
    bridge.begin("Assign phases");
    setPhases(bridge, plan);
    bridge.commit();
    auto saved = loadProjectBytes(projectBytes(bridge));
    saved.parts.clear();
    check(readPhases(saved) == plan, "independent saved phase regions");
    bridge.undo();
    check(readPhases(bridge).rows.empty(), "undo phase change");

    World span;
    span.title = "North crossing";
    for (int x = -128; x < 128; ++x)
        span.put({x, 65, -3}, block("stone"));
    QByteArray pdf;
    QBuffer out(&pdf);
    check(out.open(QIODevice::WriteOnly), "open print buffer");
    auto sheets = printPhases(out, span, splitPhases(span.bounds(), 0));
    check(sheets == 8 && pdf.startsWith("%PDF") && pdf.contains("%%EOF"),
          "256-block span across eight sheets");

    e.load(viaduct());
    bool handled = false;
    QTimer::singleShot(0, [&] {
        auto d = qobject_cast<QDialog *>(QApplication::activeModalWidget());
        if (!d || d->objectName() != "phaseDialog") {
            if (d)
                d->reject();
            return;
        }
        auto button = [&](QString key) { return d->findChild<QPushButton *>("phase" + key); };
        button("Parts")->click();
        bool blocked = !button("PDF")->isEnabled();
        auto table = d->findChild<QTableWidget *>("phaseTable");
        table->item(1, 1)->setText("Gate team");
        d->findChild<QCheckBox *>("phasePriority")->click();
        handled = blocked && button("PDF")->isEnabled() && button("CSV")->isEnabled();
        button("Save")->click();
    });
    showPhases(e);
    auto edited = readPhases(e.w);
    check(handled && edited.prioritize && edited.rows.at(1).crew == "Gate team",
          "review and approve overlapping phase rows");
}
