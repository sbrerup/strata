#include "team.h"
#include "details.h"
#include "editor.h"
#include "metadata.h"
#include "parts.h"
#include "revisions.h"

namespace {
QString material(const World &w, Pos p) {
    if (w.get(p))
        return nameOf(w.get(p)) + (w.tile(p) ? " + data" : "");
    return w.intent.clears(p) ? "Clear" : "Leave untouched";
}
bool same(const World &a, const World &b, Pos p) {
    return metadata::sameCell(a, b, p) && (a.get(p) || a.intent.clears(p) == b.intent.clears(p));
}
void writeCell(World &w, const World &src, Pos p) {
    if (w.tile(p) && !src.tile(p))
        w.put(p, 0);
    w.put(p, src.get(p), src.tile(p));
}
template <class T> QList<QString> keys(const QMap<QString, T> &a, const QMap<QString, T> &b) {
    QSet<QString> result(a.keyBegin(), a.keyEnd());
    for (auto i = b.keyBegin(); i != b.keyEnd(); ++i)
        result.insert(*i);
    auto sorted = result.values();
    sorted.sort();
    return sorted;
}
template <class T> bool equalAt(const QMap<QString, T> &a, const QMap<QString, T> &b, const QString &key) {
    auto first = a.constFind(key), second = b.constFind(key);
    if (first == a.cend() || second == b.cend())
        return (first == a.cend()) == (second == b.cend());
    return *first == *second;
}
QMap<QString, Part> indexed(const World &w) {
    QMap<QString, Part> result;
    for (const auto &part : w.parts)
        result.insert(part.uid, part);
    return result;
}
QMap<QString, Tag> objects(const World &w) {
    QMap<QString, Tag> result;
    QHash<QString, int> seen;
    for (const auto &obj : w.entities.list) {
        Tag id;
        for (auto name : {"UUID", "uuid", "UUIDMost", "UUIDLeast"})
            if (obj.at(name).type)
                id[name] = obj.at(name);
        QString key;
        if (!id.fields.empty())
            key =
                QString::fromLatin1(QCryptographicHash::hash(encode(id), QCryptographicHash::Sha256).toHex());
        else {
            auto p = entityCell(obj);
            auto stem = obj.text("id") + " " + (p ? coords(*p) : "unknown");
            key = stem + " " + QString::number(++seen[stem]);
        }
        if (result.contains(key))
            fail("An entity UUID occurs more than once. Resolve the duplicate first.");
        result[key] = obj;
    }
    return result;
}
QString fileStem(QString s) {
    auto clean = s.trimmed().replace(QRegularExpression("[^a-zA-Z0-9_-]+"), "-").left(64);
    if (clean.isEmpty() || clean == "-")
        fail("Name the branch or component using letters or numbers.");
    return clean;
}
} // namespace
MergePlan mergeDrafts(const World &ours, const World &theirs, const QMap<QString, bool> &take) {
    auto id = approvedRevision(ours);
    if (id.isEmpty() || id != approvedRevision(theirs))
        fail("Both drafts need the same approved checkpoint. Fork the approved project before editing.");
    auto original = approvedDesign(ours);
    if (!original)
        fail("The common revision is missing.");
    const auto &base = *original;
    MergePlan plan;
    plan.result = metadata::snapshot(ours);
    auto &out = plan.result;
    auto resolve = [&](QString key, QString label, QString local, QString remote, std::optional<Pos> p = {}) {
        if (!take.contains(key))
            plan.conflicts.append({key, label, local, remote, p});
        return take.value(key, false);
    };
    // Visit each candidate once. Coverage differences can include cells that
    // have never held a block in any of the three versions.
    Set cells;
    auto add = [&](Pos p) {
        if (!same(base, theirs, p) && !same(ours, theirs, p))
            cells.insert(p);
        if (cells.size() > 3000000)
            fail("Review the project in smaller branches (up to three million changes).");
    };
    base.visit(base.bounds(), [&](Pos p, Id) { add(p); });
    theirs.visit(theirs.bounds(), [&](Pos p, Id) {
        if (!base.get(p))
            add(p);
    });
    if (base.intent != theirs.intent) {
        auto old = coverageSections(base.intent, base.intent.bounds()),
             now = coverageSections(theirs.intent, theirs.intent.bounds());
        auto walk = [&](const auto &a, const auto &b) {
            for (const auto &[k, bits] : a) {
                auto other = b.find(k);
                if (other != b.end() && bits == other->second)
                    continue;
                for (int i = 0; i < 4096; ++i)
                    if (bits.testBit(i) && (other == b.end() || !other->second.testBit(i)))
                        add(k * 16 + local(i));
            }
        };
        walk(old, now);
        walk(now, old);
    }
    std::vector<Pos> ordered(cells.begin(), cells.end());
    std::sort(ordered.begin(), ordered.end(),
              [](Pos a, Pos b) { return std::tie(a.y, a.z, a.x) < std::tie(b.y, b.z, b.x); });
    bool importMask = ours.intent == base.intent;
    bool useRemoteMask = importMask;
    QList<Pos> changed;
    for (auto p : ordered) {
        if (!same(base, ours, p) &&
            !resolve("block/" + coords(p), coords(p, ", "), material(ours, p), material(theirs, p), p)) {
            if (theirs.intent.clears(p) != ours.intent.clears(p))
                useRemoteMask = false;
            continue;
        }
        if (plan.remote.size() < 384)
            plan.remote << p;
        ++plan.incoming;
        writeCell(out, theirs, p);
        if (ours.intent.clears(p) != theirs.intent.clears(p))
            changed.append(p);
    }
    if (useRemoteMask)
        out.intent = theirs.intent;
    else if (!changed.empty()) {
        // Preserve unchanged named regions. Fold contiguous edits into runs.
        for (int i = 0; i < changed.size();) {
            Pos lo = changed[i++], hi = lo;
            auto clear = theirs.intent.clears(lo);
            while (i < changed.size() && changed[i] == hi + Pos(1, 0, 0) &&
                   theirs.intent.clears(changed[i]) == clear)
                hi = changed[i++];
            out.intent.mark({lo, hi}, clear);
        }
    }
    auto combine = [&](QString category, const auto &common, const auto &mine, const auto &remote) {
        auto merged = mine;
        for (auto k : keys(common, remote)) {
            if (equalAt(common, remote, k) || equalAt(mine, remote, k))
                continue;
            if (!equalAt(common, mine, k) && !resolve(category + "/" + k, category + "   ·   " + k,
                                                      mine.contains(k) ? "Local version" : "Removed",
                                                      remote.contains(k) ? "Peer version" : "Removed"))
                continue;
            if (remote.contains(k))
                merged[k] = remote.value(k);
            else
                merged.remove(k);
        }
        return merged;
    };
    auto parts = combine("Part", indexed(base), indexed(ours), indexed(theirs));
    out.parts.clear();
    for (const auto &part : ours.parts)
        if (parts.contains(part.uid))
            out.parts << parts.take(part.uid);
    for (const auto &part : theirs.parts)
        if (parts.contains(part.uid))
            out.parts << parts.take(part.uid);
    if (theirs.entities != base.entities && ours.entities != theirs.entities) {
        auto objectsById = combine("Object", objects(base), objects(ours), objects(theirs));
        out.entities = Tag::array();
        for (const auto &obj : std::as_const(objectsById))
            out.entities.list.push_back(obj);
    }
    auto metadataMap = [](const World &w) {
        auto extensions = w.extensions;
        for (auto key : {"History", "Reconciliation", "Notes"})
            extensions.remove(key);
        return extensions;
    };
    auto other = combine("Settings", metadataMap(base), metadataMap(ours), metadataMap(theirs));
    for (auto k : {"History", "Reconciliation", "Notes"})
        if (ours.extensions.contains(k))
            other[k] = ours.extensions.value(k);
    out.extensions = std::move(other);
    if (theirs.extensions.contains("Notes")) {
        auto &notes = out.extensions["Notes"];
        for (const auto &[k, t] : theirs.extensions.value("Notes").fields)
            notes.fields.try_emplace(k, t);
    }
    if (plan.conflicts.isEmpty()) {
        validateParts(out.parts);
        validateSiteEdit(out);
    }
    return plan;
}

void leaveTeam(Editor &e) {
    e.peerTimer.stop();
    e.sharedPath.clear();
    e.draftPath.clear();
    e.sharedBase.clear();
    e.peerFiles.clear();
    e.peerVersions.clear();
    e.v->peerCells.clear();
    e.v->peerClashes.clear();
    e.v->update();
}
static void exchangeDrafts(Editor &e) {
    if (e.draftPath.isEmpty() || e.w.active || QApplication::activeModalWidget())
        return;
    if (approvedRevision(e.w) != e.sharedBase) {
        leaveTeam(e);
        e.notify("Approval changed    ·    Rejoin to share the new revision");
        return;
    }
    if (e.lastPublished != e.w.revision) {
        writeFile(e.w, e.draftPath, deliveryBounds(e.w));
        e.lastPublished = e.w.revision;
        e.peerVersions.clear();
    }
    QMap<QString, QPair<qint64, qint64>> versions;
    for (auto file : QDir(e.sharedPath).entryInfoList({"*.draft.strata"}, QDir::Files | QDir::NoSymLinks)) {
        if (file.absoluteFilePath() == e.draftPath)
            continue;
        versions[file.absoluteFilePath()] = {file.lastModified().toMSecsSinceEpoch(), file.size()};
    }
    if (versions == e.peerVersions && e.peerFiles == versions.keys())
        return;
    e.peerVersions = versions;
    e.peerFiles = versions.keys();
    e.v->peerCells.clear();
    e.v->peerClashes.clear();
    for (const auto &file : e.peerFiles) {
        auto peer = loadFile(file);
        if (approvedRevision(peer) != e.sharedBase)
            continue;
        auto plan = mergeDrafts(e.w, peer);
        if (e.v->peerCells.size() < 384)
            e.v->peerCells += plan.remote.mid(0, 384 - e.v->peerCells.size());
        for (const auto &conflict : plan.conflicts)
            if (conflict.position && e.v->peerClashes.size() < 128)
                e.v->peerClashes << *conflict.position;
    }
    e.v->update();
    if (!e.v->peerCells.empty() || !e.v->peerClashes.empty())
        e.notify("Team updates    ·    Plan → Team review");
}
void syncDraft(Editor &e) {
    try {
        exchangeDrafts(e);
        e.draftFailures = 0;
    } catch (const std::exception &ex) {
        // Windows cannot replace a draft while someone reads it, or open one that is
        // being replaced. Try again on the next tick, unless the problem lasts.
        e.peerVersions.clear();
        if (++e.draftFailures < 5)
            return;
        leaveTeam(e);
        e.notify("Sharing stopped    ·    " + QString::fromUtf8(ex.what()));
    }
}
void shareDraft(Editor &e, QString folder, QString author) {
    if (approvedRevision(e.w).isEmpty())
        fail("Approve a common revision before sharing.");
    auto path = QDir(folder);
    if (!path.exists())
        fail("Select a shared project folder.");
    auto file = path.absoluteFilePath(fileStem(author) + "-" + metadata::uid().left(10) + ".draft.strata");
    writeFile(e.w, file, deliveryBounds(e.w));
    leaveTeam(e);
    e.draftPath = file;
    e.sharedPath = folder;
    e.sharedBase = approvedRevision(e.w);
    e.lastPublished = e.w.revision;
    e.draftFailures = 0;
    e.peerTimer.setInterval(1250);
    e.peerTimer.start();
}

namespace {
void review(Editor &e, const World &peer) {
    auto plan = mergeDrafts(e.w, peer);
    if (plan.conflicts.size() > 5000)
        fail("Resolve the large overlapping regions in smaller branches before merging.");
    QDialog d(&e);
    d.setObjectName("mergeDialog");
    d.setWindowTitle("Compare drafts");
    d.resize(890, 575);
    auto layout = new QVBoxLayout(&d);
    auto title = new QLabel;
    title->setWordWrap(true);
    layout->addWidget(title);
    auto table = new QTableWidget(plan.conflicts.size(), 4);
    table->setObjectName("mergeTable");
    table->setHorizontalHeaderLabels({"Conflict", "This draft", "Peer draft", "Use"});
    table->horizontalHeader()->setSectionResizeMode(QHeaderView::Stretch);
    table->setEditTriggers(QAbstractItemView::NoEditTriggers);
    layout->addWidget(table);
    auto details = new QListWidget;
    layout->addWidget(details);
    QMap<QString, bool> choices;
    auto buttons = new QDialogButtonBox(QDialogButtonBox::Cancel);
    auto apply = buttons->addButton("Merge into draft", QDialogButtonBox::AcceptRole);
    apply->setObjectName("mergeApply");
    layout->addWidget(buttons);
    QObject::connect(buttons, &QDialogButtonBox::accepted, &d, &QDialog::accept);
    QObject::connect(buttons, &QDialogButtonBox::rejected, &d, &QDialog::reject);
    auto conflicts = plan.conflicts;
    auto refresh = [&] {
        apply->setEnabled(false);
        try {
            plan = mergeDrafts(e.w, peer, choices);
            auto diff = compareDesigns(e.w, plan.result);
            title->setText(QString("%1 unresolved conflicts    ·    ").arg(plan.conflicts.size()) +
                           diff.summary() +
                           "\nDouble-click a block to frame it. The approved revision and peer branch will "
                           "remain unchanged.");
            details->clear();
            for (auto p : plan.remote)
                details->addItem(coords(p, ", ") + "    " + material(e.w, p) + " → " +
                                 material(plan.result, p));
            apply->setEnabled(plan.conflicts.isEmpty());
        } catch (const std::exception &ex) {
            title->setText(ex.what());
        }
    };
    auto frame = [&](Pos p) {
        e.v->target = V3(p) + .5f;
        e.v->distance = 16;
        e.v->update();
    };
    QObject::connect(table, &QTableWidget::cellActivated, &d, [&](int i, int) {
        if (conflicts[i].position)
            frame(*conflicts[i].position);
    });
    QObject::connect(details, &QListWidget::itemActivated, &d,
                     [&](QListWidgetItem *item) { frame(plan.remote.at(details->row(item))); });
    for (int i = 0; i < conflicts.size(); ++i) {
        auto c = conflicts[i];
        table->setItem(i, 0, new QTableWidgetItem(c.description));
        table->setItem(i, 1, new QTableWidgetItem(c.ours));
        table->setItem(i, 2, new QTableWidgetItem(c.theirs));
        auto box = new QComboBox;
        box->addItems({"Choose…", "This draft", "Peer draft"});
        table->setCellWidget(i, 3, box);
        QObject::connect(box, &QComboBox::currentIndexChanged, &d, [&, key = c.key](int value) {
            if (!value)
                choices.remove(key);
            else
                choices[key] = value == 2;
            refresh();
        });
    }
    refresh();
    if (d.exec() && apply->isEnabled()) {
        QScopedValueRollback guard(e.v->connectBlocks, false);
        e.apply("Merge peer draft", [&] {
            if (!plan.conflicts.isEmpty())
                fail("Resolve all conflicts before merging.");
            // Keep a recoverable branch even after closing the editor.
            checkpoint(e, "Before merge", false);
            plan.result.extensions["History"] = e.w.extensions.value("History");
            adoptGeometry(e.w, plan.result);
        });
    }
}
} // namespace
void showTeam(Editor &e) {
    try {
        QDialog d(&e);
        d.setWindowTitle("Team review");
        d.setObjectName("teamDialog");
        d.resize(640, 380);
        auto l = new QVBoxLayout(&d);
        l->setContentsMargins(20, 18, 20, 18);
        l->setSpacing(10);
        auto intro = new QLabel(e.draftPath.isEmpty()
                                    ? "Start from a copy of the same approved project. A shared folder can "
                                      "show peer changes in real time. You decide which changes to merge."
                                    : "Sharing this draft every time it changes. Blue outlines show peer "
                                      "changes. Red outlines mark conflicts.\n" +
                                          e.draftPath);
        intro->setTextFormat(Qt::PlainText);
        intro->setWordWrap(true);
        l->addWidget(intro);
        auto peers = new QListWidget;
        // The live folder can change while the dialog is open.
        const auto paths = e.peerFiles;
        for (auto path : paths)
            peers->addItem(QFileInfo(path).fileName());
        peers->setAccessibleName("Shared branches");
        peers->setVisible(!paths.isEmpty());
        if (paths.isEmpty()) {
            auto empty = new QLabel("No peer branches yet. You can compare a project file at any time.");
            empty->setObjectName("muted");
            empty->setWordWrap(true);
            l->addWidget(empty, 1);
        } else
            peers->setCurrentRow(0);
        l->addWidget(peers);
        auto action = [&](QString label, int code) {
            auto btn = new QPushButton(label);
            btn->setAutoDefault(false);
            l->addWidget(btn);
            QObject::connect(btn, &QPushButton::clicked, &d, [&, code] { d.done(code); });
            return btn;
        };
        action(e.draftPath.isEmpty() ? "Share a live branch…" : "Stop sharing", 2);
        auto reviewPeer = action("Review selected branch…", 3);
        reviewPeer->setEnabled(peers->currentRow() >= 0);
        QObject::connect(peers, &QListWidget::currentRowChanged, &d,
                         [reviewPeer](int row) { reviewPeer->setEnabled(row >= 0); });
        QObject::connect(peers, &QListWidget::itemActivated, reviewPeer, &QPushButton::click);
        action("Compare another project…", 4);
        action("Save selection to component library…", 5)->setEnabled(e.w.selection.has_value());
        action("Insert library component…", 6);
        auto close = new QDialogButtonBox(QDialogButtonBox::Close);
        l->addWidget(close);
        QObject::connect(close, &QDialogButtonBox::rejected, &d, &QDialog::reject);
        int result = d.exec();
        if (result == 2) {
            if (!e.draftPath.isEmpty()) {
                leaveTeam(e);
                return;
            }
            auto dir = QFileDialog::getExistingDirectory(&e, "Shared project folder");
            if (dir.isEmpty())
                return;
            auto person = QInputDialog::getText(
                &e, "Share project",
                "Every saved edit, survey and review in this project will be visible in the selected "
                "folder.\nSharing stops when you leave this project. The last file remains.\n\nBranch name");
            if (!person.trimmed().isEmpty())
                shareDraft(e, dir, person);
        } else if (result == 3 || result == 4) {
            auto path = result == 3 ? paths.value(peers->currentRow())
                                    : QFileDialog::getOpenFileName(&e, "Compare draft", e.sharedPath,
                                                                   "Strata project (*.strata)");
            if (!path.isEmpty())
                review(e, loadFile(path));
        } else if (result == 5 && e.w.selection) {
            auto path = QFileDialog::getSaveFileName(&e, "Shared component", e.sharedPath,
                                                     "Strata component (*.strata)");
            if (path.isEmpty())
                return;
            if (!path.endsWith(".strata", Qt::CaseInsensitive)) {
                path += ".strata";
                if (QFileInfo::exists(path) &&
                    QMessageBox::question(&e, "Replace component?", path) != QMessageBox::Yes)
                    return;
            }
            Pattern component;
            component.copy(e.w, *e.w.selection, true);
            World kit;
            component.stamp(kit, {});
            kit.title = QFileInfo(path).completeBaseName();
            if (sourcePart(kit, Box({}, component.size - 1)) < 0)
                kit.parts.append({kit.title, Box({}, component.size - 1), {}});
            validateParts(kit.parts);
            writeFile(kit, path, deliveryBounds(kit));
        } else if (result == 6) {
            auto path = QFileDialog::getOpenFileName(&e, "Insert component", e.sharedPath,
                                                     "Strata component (*.strata)");
            if (!path.isEmpty())
                e.open(path, true);
        }
    } catch (const std::exception &ex) {
        QMessageBox::warning(&e, "Team review", ex.what());
    }
}
