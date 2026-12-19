#include "reconcile.h"
#include "details.h"
#include "editor.h"
#include "installed.h"
#include "metadata.h"
#include "phases.h"
#include "planning.h"
#include "revisions.h"
#include "site.h"

namespace {
const QString key = "Reconciliation";
const QStringList states = {"Complete", "Outstanding", "Different", "Conflict", "New on site"};
const QStringList choices = {"Review", "Correct", "Keep as context", "Adopted", "Clear"};
const QColor colors[] = {"#69d9a0", "#83bbff", "#ffd681", "#ff878a", "#c19af5"};
const QStringList icons = {"✓", "→", "≠", "!", "+"};

QString now() {
    return QDateTime::currentDateTimeUtc().toString(Qt::ISODateWithMs);
}
QByteArray digest(QByteArray bytes) {
    return QCryptographicHash::hash(bytes, QCryptographicHash::Sha256);
}

const Tag &history(const World &w) {
    auto entry = w.extensions.constFind(key);
    static const Tag empty;
    if (entry == w.extensions.cend())
        return empty;
    if (entry->value("Version") != 1)
        fail("Unknown reconciliation format.");
    return entry.value();
}

// A survey belongs to one fixed coordinate system. Never silently compare
// retained decisions against a newly attached site at a different anchor.
QByteArray siteKey(const World &w) {
    auto site = siteContext(w);
    if (!site)
        fail("Attach the original survey in Site before comparing construction.");
    return digest(w.extensions.constFind("Survey")->at("Terrain").bytes);
}

World snapshot(const Tag &record) {
    auto data = record.at("Data").bytes;
    if (data.isEmpty())
        fail("Missing saved construction snapshot.");
    return loadProjectBytes(data);
}

QString decisionKey(const SiteReview &review, const SiteDifference &d) {
    if (d.change >= 0)
        return "installed/" + QString::number(review.changes[d.change].index);
    return coords(d.pos, ",") + (d.objects ? "/entities" : "");
}

QString objectLabel(const Tag &objects, bool details = false) {
    QStringList names;
    for (auto &o : objects.list)
        names << (details ? describeDetail(o) : o.text("id"));
    return names.empty() ? "No object" : names.join(", ");
}

QByteArray targetKey(const World &w, Pos p) {
    Tag t;
    t["State"] = nameOf(w.get(p));
    if (auto tile = w.tile(p)) {
        auto &detail = t["Detail"] = *tile;
        for (auto axis : {"x", "y", "z"})
            detail.fields.erase(axis);
    }
    t["Planned"] = int(w.get(p) || w.intent.clears(p));
    return digest(encode(t));
}

QByteArray decisionTarget(const World &w, const SiteReview &review, const SiteDifference &d,
                          bool adopt = false) {
    if (d.change >= 0)
        return review.changes[d.change].fingerprint();
    return d.objects ? objectKey(review.furniture.at(d.pos)[adopt ? 1 : 2]) : targetKey(w, d.pos);
}

// A material change on the same form is a suggested substitution. An
// unrelated obstruction, missing structure or new wall in an opening is a conflict.
bool comparable(Id design, Id actual) {
    if (!design || !actual)
        return false;
    auto a = base(nameOf(design)), b = base(nameOf(actual));
    if (a == b)
        return true;
    if (!a.startsWith("minecraft:") || !b.startsWith("minecraft:"))
        return false;
    for (auto suffix :
         {"_slab", "_planks", "_stairs", "_wall", "_fence", "_gate", "_wool", "_log", "_door", "_trapdoor",
          "_glass", "_pane", "_leaves", "_terracotta", "_concrete", "_bricks", "_tiles", "_sign", "_wood"})
        if (a.endsWith(suffix) && b.endsWith(suffix))
            return true;
    auto masonry = [](QString name) {
        for (auto suffix : {"stone", "bricks", "tiles", "terracotta", "concrete", "cobblestone", "granite",
                            "andesite", "diorite", "tuff", "deepslate"})
            if (name.endsWith(suffix))
                return true;
        return false;
    };
    return masonry(a) && masonry(b);
}

bool mayDecide(const SiteDifference &d, Decision choice) {
    if (d.change >= 0)
        return !d.protectedCell && choice == (d.withdrawn ? Decision::Clear : Decision::Repair);
    if (d.withdrawn)
        return choice == Decision::Preserve || (!d.protectedCell && choice == Decision::Clear);
    if (d.protectedCell || d.status == Completion::Complete)
        return false;
    if (choice == Decision::Repair)
        return (!d.objects || d.mayAdd) &&
               (d.status == Completion::Conflict || d.status == Completion::Different);
    if (choice == Decision::Preserve)
        return d.status == Completion::NewOnSite;
    return choice == Decision::Adopt && d.status != Completion::Outstanding;
}
} // namespace

bool hasInstalledObjects(const World &w) {
    const auto &archive = history(w);
    const auto &agreed = archive.at("Surveys").at(archive.text("Agreed"));
    return !agreed.at("Installed").list.empty() && siteContext(w) && agreed.at("Site").bytes == siteKey(w);
}

QString recordSurvey(World &w, const World &incoming, Pos anchor, int orientation) {
    auto fingerprint = siteKey(w);
    auto previous = history(w).text("Agreed");
    if (!previous.isEmpty() && history(w).at("Surveys").at(previous).at("Site").bytes != fingerprint)
        previous.clear();
    World aligned;
    attachSite(aligned, incoming, anchor, orientation);
    auto terrain = siteContext(aligned);
    QString id = metadata::uid();
    Tag r;
    r["Name"] = incoming.title;
    r["Time"] = now();
    r["Anchor"] = metadata::point(anchor);
    r["Orientation"] = orientation;
    r["Previous"] = previous;
    r["Site"] = metadata::blob(fingerprint);
    r["Data"] = metadata::blob(projectBytes(terrain->terrain));
    auto &archive = w.extensions[key];
    archive["Version"] = 1;
    archive["Surveys"][id] = std::move(r);
    archive["Current"] = id;
    projectBytes(w);
    return id;
}

SiteReview reconcileSite(const World &w) {
    SiteReview report;
    auto site = siteContext(w);
    if (!site)
        fail("Attach an original survey first.");
    const auto &archive = history(w);
    report.snapshot = archive.text("Current");
    if (report.snapshot.isEmpty())
        return report;
    const auto &record = archive.at("Surveys").at(report.snapshot);
    if (record.at("Site").bytes != siteKey(w))
        fail("The original survey changed. Import a fresh complete snapshot for this site.");
    auto agreedId = archive.text("Agreed") == report.snapshot ? report.snapshot : record.text("Previous");
    const auto &baseline = archive.at("Surveys").at(agreedId);
    report.agreed = agreedId.isEmpty() ? site->terrain : snapshot(baseline);
    report.incoming = snapshot(record);
    // Only cells actually built for an agreed proposal require a withdrawal
    // decision. Survey terrain and additions kept as context remain untouched.
    const auto &placed = baseline.at("Placed").bytes;
    World built;
    if (!placed.isEmpty())
        built = loadProjectBytes(placed);
    report.approval = approvedRevision(w);
    if (auto approved = approvedDesign(w)) {
        auto diff = compareDesigns(w, *approved);
        report.approved = !diff.added && !diff.removed && !diff.updated && !diff.changedIntent &&
                          !diff.objects && approved->dataVersion == w.dataVersion && siteContext(*approved) &&
                          siteKey(*approved) == siteKey(w);
    }

    auto &before = report.agreed, &current = report.incoming;
    auto masks = coverageSections(w.intent, w.intent.bounds());
    const auto &decisions = archive.at("Decisions").at(report.snapshot);
    auto furniture = surveyObjects(current, w, deliveryBounds(w));
    furniture.groups.clear();
    auto missing = compareInstallations(w, baseline.at("Installed"), report);
    auto add = [&](SiteDifference d, bool same) {
        if (!decisions.fields.empty()) {
            const auto &entry = decisions.at(decisionKey(report, d));
            if (entry.type && entry.at("Target").bytes == decisionTarget(w, report, d)) {
                auto choice = Decision(entry.value("Action"));
                if (mayDecide(d, choice) || (choice == Decision::Adopt && same))
                    d.decision = choice;
            }
        }
        ++report.counts[int(d.status)];
        if (d.included())
            ++report.work;
        if (report.cells.size() >= 8000000)
            fail("A single comparison supports up to eight million changes and placements.");
        report.cells.append(d);
    };
    auto protectedObject = [&](const Tag &obj) {
        auto footprint = entityFootprint(obj);
        return std::ranges::any_of(site->protectedAreas, [&](Box b) { return b.intersects(footprint); });
    };
    QSet<QString> removals;
    for (int i = 0; i < report.changes.size(); ++i) {
        const auto &change = report.changes[i];
        Pos p = *entityCell(change.incoming);
        bool locked =
            protectedObject(change.incoming) || (!change.removal() && protectedObject(change.proposed));
        if (change.removal())
            removals.insert(change.incoming.text("id"));
        auto status =
            locked || change.removal() || change.ambiguous ? Completion::Conflict : Completion::Different;
        add({p, status, Decision::Review, locked, true, false, change.removal(), i}, false);
    }
    for (const auto &[pos, objects] : report.furniture) {
        const auto &[old, seen, wanted] = objects;
        bool planned = !wanted.list.empty(),
             changed = missing.contains(pos) || objectKey(old) != objectKey(seen);
        if (!planned && !changed)
            continue;
        bool same = objectKey(wanted) == objectKey(seen);
        bool locked = isProtected(site.get(), pos) || std::ranges::any_of(wanted.list, protectedObject) ||
                      std::ranges::any_of(seen.list, protectedObject);
        // More than one re-created object may have lost its design UUID.
        // Never ship the other end of a possible move ahead of its removal.
        bool safe = furniture.additions.contains(pos) &&
                    std::ranges::none_of(wanted.list,
                                         [&](const Tag &obj) { return removals.contains(obj.text("id")); });
        using C = Completion;
        C status = locked && (changed || (planned && !same))                        ? C::Conflict
                   : !planned                                                       ? C::NewOnSite
                   : same                                                           ? C::Complete
                   : safe && !changed                                               ? C::Outstanding
                   : !seen.list.empty() && objectLabel(seen) == objectLabel(wanted) ? C::Different
                                                                                    : C::Conflict;
        add({pos, status, Decision::Review, locked, true, safe}, same);
    }
    auto inspect = [&](Pos p) {
        auto it = masks.find(section(p));
        bool planned = w.get(p) || (it != masks.end() && it->second.testBit(offset(p)));
        bool changed = !metadata::sameCell(current, before, p);
        bool withdrawn = !planned && current.get(p) && built.get(p);
        if (!planned && !changed && !withdrawn)
            return;
        bool same = metadata::sameCell(w, current, p);
        bool locked = isProtected(site.get(), p) ||
                      ((withdrawn || (planned && !same)) && furniture.occupied.contains(p));
        using C = Completion;
        C status = withdrawn || (locked && (changed || (planned && !same))) ? C::Conflict
                   : !planned                                               ? C::NewOnSite
                   : same                                                   ? C::Complete
                   : !changed                                               ? C::Outstanding
                   : comparable(w.get(p), current.get(p))                   ? C::Different
                                                                            : C::Conflict;
        add({p, status, Decision::Review, locked, false, false, withdrawn}, same);
    };
    // Visit the sparse union exactly once, including a clear whose old support
    // has disappeared. Unchanged terrain outside the proposal is not work.
    w.visit(w.bounds(), [&](Pos p, Id) { inspect(p); });
    before.visit(before.bounds(), [&](Pos p, Id) {
        if (!w.get(p))
            inspect(p);
    });
    current.visit(current.bounds(), [&](Pos p, Id) {
        if (!w.get(p) && !before.get(p))
            inspect(p);
    });
    for (const auto &[k, mask] : masks)
        for (int i = 0; i < 4096; ++i)
            if (mask.testBit(i)) {
                auto p = k * 16 + local(i);
                if (!w.get(p) && !before.get(p) && !current.get(p))
                    inspect(p);
            }
    std::sort(report.cells.begin(), report.cells.end(), [](auto a, auto b) {
        return std::tie(a.pos.y, a.pos.z, a.pos.x, a.change) < std::tie(b.pos.y, b.pos.z, b.pos.x, b.change);
    });
    return report;
}

void resolveSite(World &w, const SiteReview &review, const QList<int> &rows, Decision choice) {
    if (review.snapshot.isEmpty() || history(w).text("Current") != review.snapshot)
        fail("Reload the current survey before deciding.");
    for (auto i : rows)
        if (i < 0 || i >= review.cells.size() || !mayDecide(review.cells[i], choice))
            fail("Choose unprotected cells that support this action.");
    for (auto i : rows) {
        const auto &d = review.cells[i];
        Pos p = d.pos;
        if (d.change >= 0) {
            if (rows.size() != 1)
                fail("Confirm each installed object separately.");
        } else if (choice == Decision::Clear) {
            if (w.get(p) || w.intent.clears(p))
                fail("The draft changed. Review the withdrawn block again.");
            w.intent.mark({p, p}, true);
        } else if (choice == Decision::Adopt && d.objects) {
            const auto &objects = review.furniture.at(p);
            for (const auto &obj : objects[2].list) {
                auto it = std::ranges::find(w.entities.list, obj);
                if (it == w.entities.list.end())
                    fail("The draft changed. Review these furnishings again.");
                w.entities.list.erase(it);
            }
            stampEntities(w, objects[1], {}, false);
        } else if (choice == Decision::Adopt) {
            auto id = review.incoming.get(p);
            if (!id || w.tile(p))
                w.put(p, 0);
            if (id)
                w.put(p, id, review.incoming.tile(p));
            else
                w.intent.mark({p, p}, true);
        }
        Tag decision;
        decision["Action"] = int(choice);
        decision["Target"] = metadata::blob(decisionTarget(w, review, d, choice == Decision::Adopt));
        decision["Time"] = now();
        w.extensions[key]["Decisions"][review.snapshot][decisionKey(review, d)] = std::move(decision);
    }
}

void agreeSurvey(World &w) {
    auto review = reconcileSite(w);
    if (review.snapshot.isEmpty())
        fail("Import the current site first.");
    if (!review.changes.empty())
        fail("Import a fresh survey showing the corrected objects before agreeing a baseline.\n" +
             review.changes.first().instructions());
    if (!review.installed.list.empty() && !review.approved)
        fail("Approve the design before recording its installed objects.");
    auto site = siteContext(w);
    World built;
    for (const auto &d : review.cells) {
        if (d.decision == Decision::Preserve)
            continue;
        if (d.status == Completion::Conflict || d.status == Completion::Different ||
            d.status == Completion::NewOnSite)
            fail("Resolve the remaining site differences before adopting a new baseline.");
        if (!d.objects && d.status == Completion::Complete && w.get(d.pos) &&
            !metadata::sameCell(site->terrain, w, d.pos))
            built.put(d.pos, w.get(d.pos));
    }
    auto &archive = w.extensions[key];
    archive["Agreed"] = review.snapshot;
    archive["Surveys"][review.snapshot]["Installed"] = std::move(review.installed);
    archive["Surveys"][review.snapshot]["ApprovalId"] = review.approval;
    archive["Surveys"][review.snapshot]["Placed"] =
        metadata::blob(built.count ? projectBytes(built) : QByteArray{});
    projectBytes(w);
}

World remainingWork(const World &w) {
    auto review = reconcileSite(w);
    if (!review.approved)
        fail("Approve this design and its site before issuing work.");
    World delta;
    delta.title = w.title + " · Remaining work";
    delta.author = w.author;
    delta.dataVersion = w.dataVersion;
    delta.description = "Approval " + review.approval + " · Survey " + review.snapshot;
    delta.extensions["WorkPackage"]["Approval"] = review.approval;
    delta.extensions["WorkPackage"]["Survey"] = review.snapshot;
    setPhases(delta, readPhases(w));
    if (!review.changes.empty()) {
        delta.extensions["WorkPackage"]["BlockedObjects"] = int(review.changes.size());
        delta.description +=
            QString(" · %1 installed object changes excluded. Resurvey required.").arg(review.changes.size());
    }
    Map<QBitArray> clears;
    for (const auto &d : review.cells) {
        if (!d.included())
            continue;
        Pos p = d.pos;
        if (d.objects) {
            stampEntities(delta, review.furniture.at(p)[2], {}, false);
        } else if (auto id = w.get(p))
            delta.put(p, id, w.tile(p));
        else {
            auto &mask = clears[section(p)];
            if (mask.isEmpty())
                mask.resize(4096);
            mask.setBit(offset(p));
        }
    }
    for (auto &[k, bits] : clears) {
        Box area;
        for (int i = 0; i < 4096; ++i)
            if (bits.testBit(i))
                area.add(k * 16 + local(i));
        PlacementIntent region;
        region.regions.append({{}, Box(k * 16, k * 16 + 15), std::move(bits)});
        delta.intent.append(region.clipped(area));
    }
    auto site = siteContext(w);
    validateSurveySupports(review.incoming, delta, site->protectedAreas);
    // A proposed support might itself be unresolved and absent from the issued package.
    if (!delta.entities.list.empty()) {
        auto check = surveyObjects(review.incoming, delta, deliveryBounds(delta));
        for (const auto &[p, objects] : check.groups)
            if (!objects[2].list.empty() && !check.additions.contains(p))
                fail("Resolve the placement and support at " + coords(p, ", ") +
                     " before issuing this object.");
    }
    return delta;
}

namespace {
PhasePlan packagePlan(const World &data) {
    auto plan = readPhases(data);
    if (plan.rows.empty())
        plan.rows.append(BuildPhase{"Remaining work", "Remaining work", {}});
    return plan;
}

// Print-only excavation markers use the same phase regions as the placements.
// Furnishing instructions are already listed separately by printPhases.
void markExcavations(const World &data, World &paper) {
    auto marker = block("strata:remove_block");
    for (const auto &[k, bits] : coverageSections(data.intent, data.intent.bounds()))
        for (int i = 0; i < 4096; ++i)
            if (bits.testBit(i)) {
                auto p = k * 16 + local(i);
                if (!data.get(p))
                    paper.put(p, marker);
            }
}

PhaseReview assignedWork(const World &data) {
    auto plan = packagePlan(data);
    auto check = [&](const World &work) {
        auto review = auditPhases(work, plan);
        if (!review.ready(plan)) {
            auto problem = review.gap ? review.gap : review.conflict;
            fail("Assign each placement, furnishing and excavation once in Construction phases. Check " +
                 coords(*problem, ", ") + ".");
        }
        return review;
    };
    auto review = check(data);
    if (data.extensions.value("WorkPackage").value("BlockedObjects"))
        review.revision = data.description;
    if (!data.intent.empty()) {
        World removals;
        markExcavations(data, removals);
        auto audit = check(removals);
        for (int i = 0; i < plan.rows.size(); ++i)
            if (audit.assigned[i])
                review.crews[plan.rows[i].crew].actions["Remove existing block"] += audit.assigned[i];
    }
    return review;
}
} // namespace

QByteArray workInventory(const World &package) {
    return crewInventory(assignedWork(package));
}

QString issueWork(World &w) {
    auto delta = remainingWork(w);
    if (!delta.count && delta.intent.empty() && delta.entities.list.empty()) {
        auto review = reconcileSite(w);
        if (!review.changes.empty())
            fail("A paste cannot remove installed objects. Use Save corrected copy and import a fresh "
                 "survey.\n" +
                 review.changes.first().instructions());
        fail("There is no approved work to issue.");
    }
    if (!readPhases(delta).rows.empty())
        assignedWork(delta);
    auto data = projectBytes(delta);
    auto &archive = w.extensions[key];
    for (const auto &[id, saved] : archive.at("Packages").fields)
        if (saved.at("Data").bytes == data)
            return id;
    auto id = metadata::uid();
    Tag entry;
    entry["Time"] = now();
    entry["Survey"] = archive.text("Current");
    entry["Approval"] = approvedRevision(w);
    entry["Data"] = metadata::blob(data);
    archive["Packages"][id] = std::move(entry);
    projectBytes(w);
    return id;
}

namespace {
QPushButton *action(QBoxLayout *row, QString title, QString name = {}) {
    auto b = new QPushButton(title);
    b->setAutoDefault(false);
    b->setObjectName(name);
    row->addWidget(b);
    return b;
}

QString extent(Box b) {
    return coords(b.lo, ", ") + "   to   " + coords(b.hi, ", ");
}

void importSurvey(Editor &e, QWidget &parent) {
    auto site = siteContext(e.w);
    if (!site)
        fail("Attach the original site before importing progress.");
    auto file = QFileDialog::getOpenFileName(&parent, "Choose a complete survey", {},
                                             "Build files (*.strata *.bp *.litematic)");
    if (file.isEmpty())
        return;
    auto world = loadFile(file);
    if (!world.count)
        fail("Choose a survey that contains the complete terrain.");
    auto bounds = deliveryBounds(world);
    bool alignedCopy = world.description.startsWith("Complete site copy · Approval ");
    QDialog d(&parent);
    d.setWindowTitle("Align complete survey");
    auto form = new QFormLayout(&d);
    form->addRow("Attached site", new QLabel(extent(site->terrain.bounds())));
    form->addRow("Incoming coordinates", new QLabel(extent(bounds)));
    auto turn = new QComboBox;
    for (int i = 0; i < 8; i++)
        turn->addItem(QString(i & 4 ? "Mirror X then %1°" : "%1°").arg(90 * (i & 3)));
    turn->setCurrentIndex(alignedCopy ? 0 : site->orientation);
    form->addRow("Orientation", turn);
    QSpinBox *xyz[3];
    for (int i = 0; i < 3; i++) {
        auto input = xyz[i] = new QSpinBox;
        input->setRange(-30000000, 30000000);
        input->setValue(turn->currentIndex() ? site->anchor[i] : bounds.lo[i]);
        form->addRow("Rotated minimum " + QString("XYZ").mid(i, 1), input);
    }
    auto target = new QLabel;
    form->addRow("Aligned coordinates", target);
    auto origin = [&] { return Pos(xyz[0]->value(), xyz[1]->value(), xyz[2]->value()); };
    auto confirm =
        new QCheckBox("I checked the alignment and full survey coverage. Missing cells count as air.");
    form->addRow(confirm);
    auto refresh = [&] {
        auto size = bounds.size();
        if (turn->currentIndex() & 1)
            std::swap(size.x, size.z);
        target->setText(extent({origin(), origin() + size - 1}));
        confirm->setChecked(false);
    };
    QObject::connect(turn, &QComboBox::currentIndexChanged, &d, refresh);
    for (auto input : xyz)
        QObject::connect(input, &QSpinBox::valueChanged, &d, refresh);
    auto buttons = new QDialogButtonBox(QDialogButtonBox::Ok | QDialogButtonBox::Cancel);
    buttons->button(QDialogButtonBox::Ok)->setEnabled(false);
    QObject::connect(confirm, &QCheckBox::toggled, buttons->button(QDialogButtonBox::Ok),
                     &QPushButton::setEnabled);
    form->addRow(buttons);
    QObject::connect(buttons, &QDialogButtonBox::accepted, &d, &QDialog::accept);
    QObject::connect(buttons, &QDialogButtonBox::rejected, &d, &QDialog::reject);
    refresh();
    if (d.exec())
        e.apply("Import construction survey",
                [&] { recordSurvey(e.w, world, origin(), turn->currentIndex()); });
}

void saveOutput(QWidget &parent, const World &data, QString suffix) {
    QFileDialog dialog(&parent, "Save construction package", "outstanding." + suffix,
                       suffix.toUpper() + " (*." + suffix + ")");
    dialog.setAcceptMode(QFileDialog::AcceptSave);
    dialog.setDefaultSuffix(suffix);
    if (!dialog.exec())
        return;
    auto path = dialog.selectedFiles().first();
    if (suffix != "pdf" && suffix != "csv") {
        writeFile(data, path, deliveryBounds(data));
        return;
    }
    QSaveFile file(path);
    if (!file.open(QIODevice::WriteOnly))
        fail(file.errorString());
    if (suffix == "csv") {
        auto bytes = workInventory(data);
        if (file.write(bytes) != bytes.size())
            fail(file.errorString());
    } else {
        World paper = metadata::snapshot(data);
        markExcavations(data, paper);
        printPhases(file, paper, packagePlan(data));
    }
    if (!file.commit())
        fail(file.errorString());
}

void showArchive(const World &w, QWidget &parent, QString selected = {}) {
    QDialog d(&parent);
    d.setWindowTitle("Survey and work package archive");
    d.resize(770, 430);
    auto layout = new QVBoxLayout(&d);
    auto list = new QListWidget;
    layout->addWidget(list, 1);
    auto &archive = history(w);
    QListWidgetItem *chosen = nullptr;
    for (auto group : {"Surveys", "Packages"})
        for (const auto &[id, r] : archive.at(group).fields) {
            bool package = r.at("Approval").type;
            auto label = r.text("Time") + "    " +
                         (package ? "Package   ·   " + id.left(8) : "Survey   ·   " + r.text("Name"));
            if (!package && id == archive.text("Agreed"))
                label += "   ·   Agreed";
            auto item = new QListWidgetItem(label, list);
            item->setData(Qt::UserRole, id);
            item->setData(Qt::UserRole + 1, QString(group));
            if (id == selected)
                chosen = item;
        }
    list->sortItems(Qt::DescendingOrder);
    auto note = new QLabel;
    note->setTextFormat(Qt::PlainText);
    note->setWordWrap(true);
    layout->addWidget(note);
    auto row = new QHBoxLayout;
    layout->addLayout(row);
    World data;
    QList<QPushButton *> outputs;
    for (QString ext : {"strata", "litematic", "bp", "pdf", "csv"}) {
        auto b = action(row, ext == "pdf"   ? "Sheets PDF…"
                             : ext == "csv" ? "Materials CSV…"
                                            : "." + ext + "…");
        outputs << b;
        QObject::connect(b, &QPushButton::clicked, &d, [&, ext] {
            try {
                saveOutput(d, data, ext);
            } catch (const std::exception &ex) {
                QMessageBox::warning(&d, "Save package", ex.what());
            }
        });
    }
    row->addStretch();
    QObject::connect(action(row, "Close"), &QPushButton::clicked, &d, &QDialog::reject);
    QObject::connect(list, &QListWidget::currentItemChanged, &d, [&](QListWidgetItem *item) {
        if (!item)
            return;
        auto id = item->data(Qt::UserRole).toString();
        auto group = item->data(Qt::UserRole + 1).toString();
        auto &record = archive.at(group).at(id);
        try {
            data = snapshot(record);
            bool package = group == "Packages";
            bool current = package && record.text("Survey") == archive.text("Current") &&
                           record.text("Approval") == approvedRevision(w);
            if (current) {
                try {
                    current = record.at("Data").bytes == projectBytes(remainingWork(w));
                } catch (const std::exception &) {
                    current = false;
                }
            }
            note->setText((package ? data.description : "Read-only survey " + id.left(8)) +
                          QString("   ·   %1 blocks   ·   %2 removals   ·   %3 objects\n%4")
                              .arg(data.count)
                              .arg(clearCount(data, deliveryBounds(data)))
                              .arg(data.entities.list.size())
                              .arg(extent(deliveryBounds(data))) +
                          (package && !current ? "\nHistorical package. Check the latest survey and issue "
                                                 "remaining work before placement."
                                               : ""));
            for (auto b : outputs)
                b->setEnabled(current || b == outputs.first());
        } catch (const std::exception &ex) {
            note->setText(ex.what());
            for (auto b : outputs)
                b->setEnabled(false);
        }
    });
    if (chosen)
        list->setCurrentItem(chosen);
    else
        list->setCurrentRow(0);
    if (list->count())
        d.exec();
}

QString detail(const World &w, Pos p) {
    return nameOf(w.get(p)) + (w.tile(p) ? "  ·  " + describeDetail(*w.tile(p)) : "");
}

void saveCorrectedCopy(const World &w, QWidget &parent) {
    auto copy = correctedSurveyCopy(w);
    QFileDialog dialog(&parent, "Save complete site copy · Never paste over an existing installation",
                       "corrected-site.strata", "Site copies (*.strata *.bp *.litematic)");
    dialog.setAcceptMode(QFileDialog::AcceptSave);
    dialog.setDefaultSuffix("strata");
    if (!dialog.exec())
        return;
    auto path = dialog.selectedFiles().first();
    if (QFileInfo::exists(path))
        fail("Choose a new file to keep the survey and previous copies intact.");
    if (!QStringList{"strata", "bp", "litematic"}.contains(QFileInfo(path).suffix().toLower()))
        fail("Use a .strata, .bp or .litematic file for the corrected copy.");
    writeFile(copy, path, deliveryBounds(copy));
    QMessageBox::information(
        &parent, "Saved complete site copy",
        "This file contains the entire incoming survey with the confirmed object "
        "corrections. Open it separately. Pasting over an existing site would "
        "duplicate objects. Verify placement and import a fresh survey before sign-off.");
}
} // namespace

void showReconciliation(Editor &e) {
    auto &w = e.w;
    QDialog d(&e);
    d.setObjectName("reconcileDialog");
    d.setWindowTitle("Construction progress");
    d.resize(QSize(1090, 650).boundedTo(e.size() - QSize(32, 60)));
    auto layout = new QVBoxLayout(&d);
    layout->setContentsMargins(18, 16, 18, 16);
    layout->setSpacing(12);
    auto top = new QHBoxLayout;
    layout->addLayout(top);
    auto load = action(top, "Import survey…", "importSurvey");
    auto archive = action(top, "Archive…");
    auto agree = action(top, "Agree baseline…", "agreeBaseline");
    top->addStretch();
    auto filter = new QComboBox;
    filter->setAccessibleName("Show locations");
    filter->setObjectName("reviewFilter");
    filter->addItems({"Needs review", "All cells"});
    for (auto name : states)
        filter->addItem(name);
    top->addWidget(filter);

    auto status = new QHBoxLayout;
    layout->addLayout(status);
    QLabel *totals[5];
    for (int i = 0; i < 5; ++i) {
        auto label = totals[i] = new QLabel;
        label->setStyleSheet("font-weight:600; color:" + colors[i].name() + "; font-size:14px;");
        status->addWidget(label);
    }
    auto location = new QLabel;
    location->setTextFormat(Qt::PlainText);
    location->setWordWrap(true);
    layout->addWidget(location);
    auto table = new QTableWidget(0, 6);
    table->setObjectName("siteDifferences");
    table->setAccessibleName("Survey comparison");
    table->setHorizontalHeaderLabels(
        {"Status", "X, Y, Z", "Last agreed", "Incoming site", "Current design", "Action"});
    table->setSelectionBehavior(QAbstractItemView::SelectRows);
    table->setEditTriggers(QAbstractItemView::NoEditTriggers);
    table->setShowGrid(false);
    table->verticalHeader()->hide();
    table->verticalHeader()->setDefaultSectionSize(34);
    table->horizontalHeader()->setSectionResizeMode(QHeaderView::Stretch);
    for (int c : {0, 1, 5})
        table->horizontalHeader()->setSectionResizeMode(c, QHeaderView::ResizeToContents);
    layout->addWidget(table, 1);
    auto empty = new QWidget;
    auto placeholder = new QVBoxLayout(empty);
    auto reason = new QLabel;
    reason->setAlignment(Qt::AlignCenter);
    reason->setWordWrap(true);
    reason->setObjectName("heading");
    auto showAll = new QPushButton("Show all cells");
    showAll->setAutoDefault(false);
    placeholder->addStretch();
    placeholder->addWidget(reason);
    placeholder->addWidget(showAll, 0, Qt::AlignCenter);
    placeholder->addStretch();
    layout->addWidget(empty, 1);
    QObject::connect(showAll, &QPushButton::clicked, &d, [filter] { filter->setCurrentIndex(1); });
    auto details = new QPlainTextEdit;
    details->setObjectName("changeDetails");
    details->setReadOnly(true);
    details->setMaximumHeight(110);
    layout->addWidget(details);
    auto controls = new QHBoxLayout;
    layout->addLayout(controls);
    auto locate = action(controls, "Locate");
    auto adopt = action(controls, "Adopt into draft", "adoptChanges");
    auto keep = action(controls, "Keep as context", "keepAsContext");
    auto clear = action(controls, "Mark for removal", "markRemoval");
    clear->setToolTip(
        "Explicitly clear withdrawn blocks in the draft. Approve the revision before issuing work.");
    auto repair = action(controls, "Schedule repair", "scheduleRepair");
    controls->addStretch();
    auto prev = action(controls, "‹");
    auto counter = new QLabel;
    controls->addWidget(counter);
    auto next = action(controls, "›");
    prev->setAccessibleName("Previous page");
    next->setAccessibleName("Next page");
    auto note = new QLabel;
    note->setTextFormat(Qt::PlainText);
    note->setWordWrap(true);
    layout->addWidget(note);
    auto bottom = new QHBoxLayout;
    layout->addLayout(bottom);
    auto approve = action(bottom, "Approve design…");
    auto copy = action(bottom, "Save corrected copy…", "correctedCopy");
    bottom->addStretch();
    auto close = action(bottom, "Close");
    auto issue = action(bottom, "Issue remaining work…", "issueRemaining");
    issue->setStyleSheet(
        "QPushButton:enabled{background:#65e4bc;color:#102d27;font-weight:700;padding:7px 14px;}");

    SiteReview report;
    QList<int> indices;
    int start = 0;
    constexpr int pageSize = 250;
    auto selected = [&] {
        QList<int> result;
        for (auto index : table->selectionModel()->selectedRows())
            result << indices.at(start + index.row());
        return result;
    };
    auto enable = [&] {
        auto rows = selected();
        bool installed = std::ranges::any_of(rows, [&](int i) { return report.cells[i].change >= 0; });
        auto all = [&](Decision c) {
            return !rows.empty() && (!installed || rows.size() == 1) &&
                   std::ranges::all_of(rows, [&](int i) { return mayDecide(report.cells.at(i), c); });
        };
        clear->setText(installed ? "Confirm removal" : "Mark for removal");
        clear->setToolTip(installed ? "Remove only this survey object in the separate corrected copy."
                                    : "Mark a withdrawn block for explicit removal in the draft.");
        repair->setText(installed ? "Confirm replacement" : "Schedule repair");
        details->setVisible(rows.size() == 1);
        if (rows.size() == 1) {
            const auto &cell = report.cells[rows.first()];
            auto r = table->selectionModel()->selectedRows().first().row();
            auto text = "Agreed    " + table->item(r, 2)->text() + "\n";
            if (installed)
                text += report.changes[cell.change].instructions();
            else
                text +=
                    "Incoming    " + table->item(r, 3)->text() + "\nDesign    " + table->item(r, 4)->text();
            details->setPlainText(text);
        }
        locate->setEnabled(rows.size() == 1);
        repair->setEnabled(all(Decision::Repair));
        keep->setEnabled(all(Decision::Preserve));
        clear->setEnabled(all(Decision::Clear));
        adopt->setEnabled(all(Decision::Adopt));
    };
    auto page = [&] {
        QSignalBlocker guard(table);
        table->clearSelection();
        int n = std::min(pageSize, int(indices.size()) - start);
        table->setRowCount(n);
        table->setVisible(n > 0);
        empty->setVisible(n == 0);
        showAll->setVisible(!report.cells.empty());
        filter->setEnabled(!report.cells.empty());
        reason->setText(report.snapshot.isEmpty()     ? "Import a survey to check construction progress."
                        : report.cells.empty()        ? "No cells to compare in this survey."
                        : filter->currentIndex() == 0 ? "No locations need review."
                                                      : "No cells match this filter.");
        for (int i = 0; i < n; ++i) {
            const auto &cell = report.cells.at(indices.at(start + i));
            Pos p = cell.pos;
            int k = int(cell.status);
            QStringList row = {icons[k] + "  " + states[k],
                               coords(p, ", "),
                               detail(report.agreed, p),
                               detail(report.incoming, p),
                               w.get(p)             ? detail(w, p)
                               : w.intent.clears(p) ? "Clear"
                                                    : "Leave untouched",
                               cell.protectedCell                    ? "Protected"
                               : cell.included()                     ? "Include"
                               : cell.status == Completion::Complete ? "Done"
                                                                     : choices[int(cell.decision)]};
            if (cell.withdrawn) {
                row[4] = "Withdrawn from design";
                row[5] = cell.decision == Decision::Preserve ? "Keep as context"
                         : cell.protectedCell                ? "Protected · keep"
                                                             : "Keep or mark for removal";
            }
            if (cell.change >= 0) {
                const auto &change = report.changes[cell.change];
                row[2] = describeDetail(change.agreed);
                row[3] = describeDetail(change.incoming);
                row[4] = describeDetail(change.proposed);
                row[5] = cell.protectedCell                  ? "Protected · blocked"
                         : cell.decision != Decision::Review ? "Await fresh survey"
                         : change.ambiguous                  ? "Check identity"
                         : change.removal()                  ? "Remove from copy"
                                                             : "Replace in copy";
            } else if (cell.objects) {
                const auto &group = report.furniture.at(p);
                for (int col = 0; col < 3; ++col)
                    row[2 + col] = objectLabel(group[col], true);
                if (!cell.mayAdd && !cell.protectedCell && cell.status != Completion::Complete &&
                    cell.status != Completion::NewOnSite)
                    row[5] = "Review in place";
            }
            for (int j = 0; j < row.size(); ++j) {
                auto item = new QTableWidgetItem(row[j]);
                if (j == 0)
                    item->setForeground(colors[k]);
                item->setToolTip(row[j]);
                table->setItem(i, j, item);
            }
        }
        prev->setEnabled(start > 0);
        next->setEnabled(start + n < indices.size());
        counter->setText(n ? QString("%1–%2 of %3").arg(start + 1).arg(start + n).arg(indices.size())
                           : "No matches");
        enable();
    };
    auto selectFilter = [&] {
        int choice = filter->currentIndex();
        start = 0;
        indices.clear();
        for (int i = 0; i < report.cells.size(); ++i) {
            auto &cell = report.cells.at(i);
            if (choice == 1 || choice == 2 + int(cell.status) ||
                (choice == 0 && (cell.change >= 0 || (cell.status != Completion::Complete &&
                                                      cell.status != Completion::Outstanding &&
                                                      cell.decision == Decision::Review))))
                indices << i;
        }
        page();
    };
    auto refresh = [&] {
        report = {};
        QString error;
        try {
            report = reconcileSite(w);
            archive->setEnabled(!history(w).at("Surveys").fields.empty());
        } catch (const std::exception &ex) {
            error = ex.what();
        }
        bool ready = !report.snapshot.isEmpty();
        agree->setEnabled(ready && report.changes.empty());
        copy->setVisible(!report.changes.empty());
        copy->setEnabled(report.approved && !report.changes.empty() &&
                         std::ranges::none_of(report.cells, [](const auto &cell) {
                             return cell.change >= 0 && cell.decision == Decision::Review;
                         }));
        approve->setEnabled(ready && !report.approved);
        issue->setEnabled(ready && report.approved && report.work > 0);
        for (int i = 0; i < 5; ++i)
            totals[i]->setText(icons[i] + "  " + states[i] + "   " + QLocale().toString(report.counts[i]));
        location->setText(
            ready ? QString("Agreed   %1     ·     Survey   %2     ·     %3")
                        .arg(report.agreed.title, report.incoming.title,
                             report.approved ? "Approved " + report.approval.left(8) : "Draft changes")
            : error.isEmpty() ? "Import a complete, aligned survey to compare the site with the design."
                              : error);
        note->setText(
            !ready ? "The original site and approved revisions stay unchanged."
            : report.changes.empty()
                ? QString("%1 locations ready. Select rows to decide. "
                          "Unresolved cells stay out of packages.")
                      .arg(report.work)
                : QString("%1 blocking object changes. Axiom and Litematica cannot remove an existing "
                          "object by pasting. Confirm each identity, save a complete corrected copy "
                          "and import a fresh survey. These changes stay out of placement packages.")
                      .arg(report.changes.size()));
        selectFilter();
    };
    auto run = [&](auto fn) {
        try {
            fn();
        } catch (const std::exception &ex) {
            QMessageBox::warning(&d, "Construction progress", ex.what());
        }
        refresh();
    };
    QObject::connect(table, &QTableWidget::itemSelectionChanged, &d, enable);
    QObject::connect(table, &QTableWidget::cellActivated, locate, &QPushButton::click);
    QObject::connect(filter, &QComboBox::currentIndexChanged, &d, selectFilter);
    QObject::connect(prev, &QPushButton::clicked, &d, [&] {
        start -= pageSize;
        page();
    });
    QObject::connect(next, &QPushButton::clicked, &d, [&] {
        start += pageSize;
        page();
    });
    QObject::connect(locate, &QPushButton::clicked, &d, [&] {
        Pos p = report.cells.at(selected().first()).pos;
        d.accept();
        e.setSelection(Box(p, p));
        e.v->fit(false);
    });
    auto decide = [&](Decision choice) {
        auto rows = selected();
        if (rows.size() == 1 && report.cells[rows.first()].change >= 0) {
            const auto &change = report.changes[report.cells[rows.first()].change];
            QMessageBox box(QMessageBox::Question, "Confirm installed object", change.instructions(),
                            QMessageBox::Yes | QMessageBox::Cancel, &d);
            box.setTextFormat(Qt::PlainText);
            box.setInformativeText("Confirm this exact object belongs to the installation. "
                                   "Only the separate copy will change.");
            box.setDefaultButton(QMessageBox::Cancel);
            if (box.exec() != QMessageBox::Yes)
                return;
        }
        QScopedValueRollback guard(e.v->connectBlocks, false);
        e.apply("Review site changes", [&] { resolveSite(w, report, rows, choice); });
        refresh();
    };
    QObject::connect(adopt, &QPushButton::clicked, &d, [&] { decide(Decision::Adopt); });
    QObject::connect(keep, &QPushButton::clicked, &d, [&] { decide(Decision::Preserve); });
    QObject::connect(clear, &QPushButton::clicked, &d, [&] { decide(Decision::Clear); });
    QObject::connect(repair, &QPushButton::clicked, &d, [&] { decide(Decision::Repair); });
    QObject::connect(copy, &QPushButton::clicked, &d, [&] { run([&] { saveCorrectedCopy(w, d); }); });
    QObject::connect(load, &QPushButton::clicked, &d, [&] { run([&] { importSurvey(e, d); }); });
    QObject::connect(archive, &QPushButton::clicked, &d, [&] { run([&] { showArchive(w, d); }); });
    QObject::connect(agree, &QPushButton::clicked, &d, [&] {
        if (QMessageBox::question(&d, "Agree baseline",
                                  "Use this survey as the agreed baseline for the next comparison? Prior "
                                  "snapshots stay in the archive.") == QMessageBox::Yes)
            run([&] { e.apply("Agree site survey", [&] { agreeSurvey(w); }); });
    });
    QObject::connect(approve, &QPushButton::clicked, &d, [&] {
        auto name =
            QInputDialog::getText(&d, "Approve current design", "New approved revision name").trimmed();
        if (!name.isEmpty())
            run([&] { e.apply("Approve construction design", [&] { checkpoint(e, name, true); }); });
    });
    QObject::connect(issue, &QPushButton::clicked, &d, [&] {
        run([&] {
            auto package = remainingWork(w);
            auto lookup = [&](Pos p) {
                auto id = package.get(p);
                return id || package.intent.clears(p) ? id : report.incoming.get(p);
            };
            auto checks = checkBuild(package, deliveryBounds(package), false, CheckScope::Contextual, lookup);
            QString prompt =
                QString("Archive %1 blocks, %2 removals and %3 entities for the approved design? "
                        "Unresolved cells are excluded.")
                    .arg(package.count)
                    .arg(clearCount(package, deliveryBounds(package)))
                    .arg(package.entities.list.size());
            if (!report.changes.empty())
                prompt += QString("\n\n%1 installed object changes still block sign-off.\n%2")
                              .arg(report.changes.size())
                              .arg(report.changes.first().instructions());
            if (checks.count)
                prompt += QString("\n\n%1 build checks need attention. First finding at %2\n%3")
                              .arg(checks.count)
                              .arg(coords(checks.issues.first().pos, ", "), checks.issues.first().reason);
            if (QMessageBox::question(&d, "Issue work package", prompt,
                                      QMessageBox::Yes | QMessageBox::Cancel,
                                      QMessageBox::Cancel) != QMessageBox::Yes)
                return;
            QString id;
            e.apply("Issue work package", [&] { id = issueWork(w); });
            if (!id.isEmpty())
                showArchive(w, d, id);
        });
    });
    QObject::connect(close, &QPushButton::clicked, &d, &QDialog::accept);
    refresh();
    d.exec();
}
