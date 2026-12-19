#include "revisions.h"
#include "editor.h"
#include "metadata.h"
#include "parts.h"
#include <bit>
namespace {
const QString archive = "History", discussion = "Notes";
const Tag &record(const World &w, const QString &id) {
    static const Tag none = Tag::scalar(0);
    auto h = w.extensions.constFind(archive);
    return h == w.extensions.cend() ? none : h->at("Records").at(id);
}
Tag viewState(const Editor &e) {
    auto v = e.v;
    Tag view;
    for (int i = 0; i < 3; i++)
        view[QString("XYZ").mid(i, 1)] = Tag::dbl(v->target[i]);
    view["Yaw"] = Tag::dbl(v->yaw);
    view["Pitch"] = Tag::dbl(v->pitch);
    view["Distance"] = Tag::dbl(v->distance);
    view["Ortho"] = int(v->ortho);
    view["Clip"] = int(v->cut);
    view["Plane"] = metadata::point(v->planeOrigin);
    view["Axis"] = v->planeAxis;
    view["Shadows"] = int(v->shadows);
    view["Grid"] = int(v->grid);
    view["Terrain"] = int(v->showTerrain);
    view["Night"] = int(v->night);
    view["Client"] = e.assets.version;
    view["Pack"] = QFileInfo(e.assets.packPath).fileName();
    view["PackSHA256"] = e.assets.packHash;
    if (e.w.selection)
        view["Selection"] = metadata::box(*e.w.selection);
    auto &swatches = view["Palette"] = Tag::array(8);
    for (auto id : e.hotbar->items)
        swatches.list.emplace_back(nameOf(id));
    view["Slot"] = e.slot;
    return view;
}
void activate(Editor &e, const Tag &view) {
    auto number = [&](QString k, double limit) {
        auto &v = view.at(k);
        if (v.type != 6 || !std::isfinite(v.asDouble()) || std::abs(v.asDouble()) > limit)
            fail("Invalid saved view.");
        return float(v.asDouble());
    };
    auto target = V3(number("X", 100000000), number("Y", 100000000), number("Z", 100000000));
    auto distance = number("Distance", 200000000), yaw = number("Yaw", 1000000),
         pitch = number("Pitch", 1.58);
    auto plane = metadata::point(view.at("Plane"));
    auto axis = view.value("Axis");
    const auto &palette = view.at("Palette").list;
    if (axis < 0 || axis > 2 || distance <= 0 || palette.size() != 9)
        fail("Invalid checkpoint camera or palette");
    QList<Id> bar;
    for (const auto &item : palette)
        bar << block(item.str);
    std::optional<Box> selection;
    if (view.at("Selection").type)
        selection = metadata::box(view.at("Selection"));
    auto v = e.v;
    if (view.value("Ortho"))
        v->setFreeCam(false);
    e.hotbar->items = bar;
    e.hotbar->choose(std::clamp(view.value("Slot"), 0, 8), false);
    e.setSelection(selection);
    v->planeOrigin = plane;
    v->ortho = view.value("Ortho");
    v->setPlane(axis);
    v->layer(plane.y, view.value("Clip"));
    v->target = target;
    v->yaw = yaw;
    v->pitch = pitch;
    v->distance = distance;
    v->grid = view.value("Grid");
    v->shadows = view.value("Shadows");
    v->showTerrain = view.value("Terrain", 1);
    v->night = view.value("Night");
    if (view.at("Client").type &&
        (view.text("Client") != e.assets.version || view.text("PackSHA256") != e.assets.packHash)) {
        auto pack = view.text("PackSHA256").isEmpty() ? QString("default resources") : view.text("Pack");
        e.notify(QString("Client preview differs · Check Java %1 and %2 in View → Client preview")
                     .arg(view.text("Client"), pack));
    }
    e.gridBtn->setChecked(v->grid);
    e.sunBtn->setChecked(v->shadows);
    v->rebuild = true;
    v->camera();
    v->update();
}
} // namespace
QString approvedRevision(const World &w) {
    return w.extensions.value(archive).text("Approved");
}
std::optional<World> checkpointDesign(const World &w, const QString &id) {
    if (id.isEmpty())
        return {};
    const auto &data = record(w, id).at("Design");
    if (data.type != 7)
        return {};
    return loadProjectBytes(data.bytes);
}
std::optional<World> approvedDesign(const World &w) {
    return checkpointDesign(w, approvedRevision(w));
}
QString checkpoint(Editor &e, QString name, bool approve) {
    auto &w = e.w;
    if (name.trimmed().isEmpty())
        fail("Give this revision a name.");
    auto picture = metadata::snapshot(w);
    picture.extensions.remove(archive);
    picture.extensions.remove("Reconciliation");
    QString id = metadata::uid();
    Tag r;
    r["Name"] = name.trimmed().left(160);
    r["Created"] = QDateTime::currentDateTimeUtc().toString(Qt::ISODateWithMs);
    r["Parent"] = approvedRevision(w);
    r["Design"] = metadata::blob(projectBytes(picture));
    r["View"] = viewState(e);
    r["Approved"] = int(approve);
    auto &h = w.extensions[archive];
    h["Records"][id] = std::move(r);
    if (approve)
        h["Approved"] = id;
    // The full archive must fit into an ordinary, reopenable project.
    projectBytes(w);
    return id;
}
void recallView(Editor &e, const QString &id) {
    activate(e, record(e.w, id).at("View"));
}
void adoptGeometry(World &w, const World &replacement) {
    if (!w.active)
        fail("Restoring a revision requires an edit.");
    validateParts(replacement.parts);
    siteContext(replacement);
    for (const auto &[k, c] : w.chunks) {
        auto it = replacement.chunks.find(k);
        if (it != replacement.chunks.end() && it->second == c)
            continue; // An unchanged copy-on-write section needs no undo entry or remesh.
        w.active->changes.try_emplace(k, c);
        w.touch(k);
    }
    for (const auto &[k, c] : replacement.chunks) {
        if (w.chunks.contains(k))
            continue;
        w.active->changes.try_emplace(k, nullptr);
        w.touch(k);
    }
    w.chunks = replacement.chunks;
    w.count = replacement.count;
    w.parts = replacement.parts;
    w.entities = replacement.entities;
    w.intent = replacement.intent;
    w.extensions = replacement.extensions;
}
void restoreCheckpoint(Editor &e, const QString &id) {
    auto &w = e.w;
    if (!w.active)
        fail("Restore a checkpoint inside a project edit.");
    auto restored = checkpointDesign(w, id);
    if (!restored)
        fail("Unable to find the chosen revision.");
    for (auto k : {archive, QString("Reconciliation"), discussion})
        if (w.extensions.contains(k))
            restored->extensions[k] = w.extensions.value(k);
    w.active->allowDetailChange = true;
    adoptGeometry(w, *restored);
}
RevisionDiff compareDesigns(const World &from, const World &to, const std::function<void(Pos)> &changed) {
    RevisionDiff d;
    auto sample = [&](Pos p) {
        if (changed)
            changed(p);
        if (d.samples.size() < 512)
            d.samples << p;
    };
    from.visit(from.bounds(), [&](Pos p, Id) {
        if (!to.get(p)) {
            ++d.removed;
            sample(p);
        } else if (!metadata::sameCell(from, to, p)) {
            ++d.updated;
            sample(p);
        }
    });
    to.visit(to.bounds(), [&](Pos p, Id) {
        if (!from.get(p)) {
            ++d.added;
            sample(p);
        }
    });
    if (from.intent != to.intent) {
        auto before = coverageSections(from.intent, from.intent.bounds());
        auto after = coverageSections(to.intent, to.intent.bounds());
        auto inspect = [&](const auto &a, const auto &b) {
            for (const auto &[k, mask] : a) {
                auto other = b.find(k);
                for (int i = 0; i < 4096; i++)
                    if (mask.testBit(i) && (other == b.end() || !other->second.testBit(i))) {
                        auto p = k * 16 + local(i);
                        if (!from.get(p) && !to.get(p)) {
                            ++d.changedIntent;
                            sample(p);
                        }
                    }
            }
        };
        inspect(before, after);
        inspect(after, before);
    }
    d.objects = from.entities != to.entities;
    d.parts = from.parts != to.parts;
    std::sort(d.samples.begin(), d.samples.end(),
              [](Pos a, Pos b) { return std::tie(a.y, a.z, a.x) < std::tie(b.y, b.z, b.x); });
    return d;
}
QString RevisionDiff::summary() const {
    auto text = QString("%1 added   ·   %2 changed   ·   %3 removed   ·   %4 clear instructions changed")
                    .arg(added)
                    .arg(updated)
                    .arg(removed)
                    .arg(changedIntent);
    if (objects)
        text += "\nEntity data changed";
    if (parts)
        text += "\nPart layout or settings changed";
    return text;
}
void pinReview(World &w, Box area, QString note) {
    if (!area.valid() || note.trimmed().isEmpty())
        fail("Select a location and enter a comment.");
    Tag t;
    t["Area"] = metadata::box(area);
    t["Text"] = note.trimmed().left(2000);
    t["Revision"] = approvedRevision(w);
    for (auto &part : w.parts) {
        for (int i = -1; i < part.copies.size(); ++i) {
            auto frame = part.occurrence(i);
            if (!frame.has(area.lo) || !frame.has(area.hi))
                continue;
            t["Part"] = part.uid;
            if (i >= 0) {
                if (!part.copyIds.contains(i))
                    part.copyIds[i] = metadata::uid();
                t["CopyId"] = part.copyIds.value(i);
            }
            t["Source"] = metadata::point(frame.lo);
            t["Size"] = metadata::point(frame.size());
            t["Basis"] = composeOrientation(part.orientations.value(i), part.basis);
            break;
        }
        if (t.at("Part").type)
            break;
    }
    w.extensions[discussion][metadata::uid()] = std::move(t);
}
QList<QPair<Box, QString>> reviewPins(const World &w) {
    QList<QPair<Box, QString>> out;
    auto notes = w.extensions.constFind(discussion);
    if (notes == w.extensions.cend())
        return out;
    for (const auto &[id, t] : notes->fields) {
        auto area = metadata::box(t.at("Area"));
        for (const auto &part : w.parts)
            if (part.uid == t.text("Part")) {
                auto base = metadata::point(t.at("Source")), size = metadata::point(t.at("Size"));
                auto initial = t.value("Basis");
                int i = t.at("CopyId").type ? part.copyIds.key(t.text("CopyId"), -2) : -1;
                if (i < -1 || i >= part.copies.size())
                    break;
                auto basis = composeOrientation(part.orientations.value(i), part.basis);
                int change = composeOrientation(basis, (initial & 4) ? initial : ((4 - initial) & 3));
                auto moved = [&](Pos p) {
                    return part.occurrence(i).lo + orientedLocal(p - base, size, change);
                };
                area = Box(moved(area.lo), moved(area.hi));
                break;
            }
        out.append({area, t.text("Text")});
    }
    return out;
}

void showRevisions(Editor &e) {
    try {
        QDialog d(&e);
        d.setWindowTitle("Review and revisions");
        d.setObjectName("revisionsDialog");
        d.resize(710, 540);
        auto l = new QVBoxLayout(&d);
        l->setContentsMargins(20, 18, 20, 18);
        l->setSpacing(10);
        auto preview = new QLabel(e.v->previewNotes());
        preview->setObjectName("previewNotes");
        preview->setTextFormat(Qt::PlainText);
        preview->setWordWrap(true);
        l->addWidget(preview);
        auto bar = new QHBoxLayout;
        l->addLayout(bar);
        auto label = new QLineEdit;
        label->setObjectName("revisionName");
        label->setPlaceholderText("Name this revision");
        label->setAccessibleName("Revision name");
        bar->addWidget(label, 1);
        auto button = [&](QBoxLayout *row, QString title, auto fn) {
            auto btn = new QPushButton(title);
            btn->setAutoDefault(false);
            row->addWidget(btn);
            QObject::connect(btn, &QPushButton::clicked, &d, fn);
            return btn;
        };
        auto list = new QListWidget;
        list->setObjectName("revisionList");
        list->setAccessibleName("Saved revisions");
        l->addWidget(list, 2);
        auto comparison = new QLabel;
        comparison->setWordWrap(true);
        l->addWidget(comparison);
        auto differences = new QListWidget;
        differences->setAccessibleName("Changed blocks");
        differences->hide();
        l->addWidget(differences, 1);
        auto selected = [&]() {
            return list->currentItem() ? list->currentItem()->data(Qt::UserRole).toString() : QString();
        };
        auto actions = new QHBoxLayout;
        l->addLayout(actions);
        auto recall = button(actions, "Recall view and palette", [&] {
            if (selected().isEmpty())
                return;
            try {
                recallView(e, selected());
                d.accept();
            } catch (const std::exception &ex) {
                QMessageBox::warning(&d, "View", ex.what());
            }
        });
        auto restore = button(actions, "Restore design…", [&] {
            auto id = selected();
            if (id.isEmpty() ||
                QMessageBox::question(&d, "Restore revision",
                                      "Replace the current design with this revision? The review archive is "
                                      "preserved. You can undo the restore.",
                                      QMessageBox::Yes | QMessageBox::Cancel,
                                      QMessageBox::Cancel) != QMessageBox::Yes)
                return;
            d.accept();
            QScopedValueRollback guard(e.v->connectBlocks, false);
            e.apply("Restore revision", [&] { restoreCheckpoint(e, id); });
        });
        auto sync = [&] {
            bool valid = !selected().isEmpty();
            recall->setEnabled(valid);
            restore->setEnabled(valid);
        };
        RevisionDiff diff;
        auto compare = [&] {
            sync();
            differences->clear();
            differences->hide();
            comparison->setToolTip({});
            try {
                auto old = checkpointDesign(e.w, selected());
                if (!old) {
                    comparison->setText("Name a checkpoint to save this view, palette and design. "
                                        "You can compare or restore it here later.");
                    return;
                }
                diff = compareDesigns(*old, e.w);
                auto description = diff.summary();
                if (!diff.samples.empty())
                    description += "\nDouble-click a changed cell or press Enter to frame it.";
                const auto current = selected();
                const auto &view = record(e.w, current).at("View");
                if (view.at("Client").type) {
                    description +=
                        QString("\nSaved view · %1 · Java %2 · %3")
                            .arg(view.value("Night") ? "Night" : "Day",
                                 view.text("Client").isEmpty() ? "unavailable" : view.text("Client"),
                                 view.text("PackSHA256").isEmpty() ? "Default" : view.text("Pack"));
                    if (view.text("Client") != e.assets.version ||
                        view.text("PackSHA256") != e.assets.packHash)
                        description += " · Local resources differ";
                    comparison->setToolTip(view.text("PackSHA256"));
                }
                comparison->setTextFormat(Qt::PlainText);
                comparison->setText(description);
                for (auto p : diff.samples)
                    differences->addItem(coords(p, ", ") + "    " + nameOf(old->get(p)) + " → " +
                                         nameOf(e.w.get(p)));
                differences->setVisible(!diff.samples.empty());
            } catch (const std::exception &ex) {
                comparison->setText(ex.what());
            }
        };
        QObject::connect(differences, &QListWidget::itemActivated, &d, [&](QListWidgetItem *item) {
            auto p = diff.samples.at(differences->row(item));
            d.accept();
            e.setSelection(Box(p, p));
            e.v->fit(false);
        });
        auto refresh = [&](QString current) {
            QSignalBlocker stop(list);
            list->clear();
            auto history = e.w.extensions.value(archive);
            QListWidgetItem *chosen = nullptr;
            for (const auto &[id, r] : history.at("Records").fields) {
                auto item = new QListWidgetItem(r.text("Created") + "    " + r.text("Name") +
                                                    (id == history.text("Approved") ? "    ✓ Approved"
                                                     : r.value("Approved") ? "    Previously approved"
                                                                           : ""),
                                                list);
                item->setData(Qt::UserRole, id);
                if (id == current)
                    chosen = item;
            }
            list->sortItems(Qt::DescendingOrder);
            list->setVisible(list->count() > 0);
            if (chosen)
                list->setCurrentItem(chosen);
            else
                list->setCurrentRow(0);
            compare();
        };
        auto create = [&](bool approve) {
            if (label->text().trimmed().isEmpty()) {
                label->setFocus();
                return;
            }
            QString id;
            e.apply(approve ? "Approve revision" : "Checkpoint",
                    [&] { id = checkpoint(e, label->text(), approve); });
            if (!id.isEmpty()) {
                refresh(id);
                label->clear();
            }
        };
        auto save = button(bar, "Checkpoint", [&] { create(false); });
        auto approve = button(bar, "Approve current", [&] { create(true); });
        save->setEnabled(false);
        approve->setEnabled(false);
        approve->setToolTip("Save the current design as the approved revision");
        QObject::connect(label, &QLineEdit::textChanged, &d, [=](QString name) {
            save->setEnabled(!name.trimmed().isEmpty());
            approve->setEnabled(save->isEnabled());
        });
        QObject::connect(label, &QLineEdit::returnPressed, save, &QPushButton::click);
        QObject::connect(list, &QListWidget::currentRowChanged, &d, compare);
        auto notes = new QListWidget;
        notes->setAccessibleName("Pinned comments");
        l->addWidget(notes);
        auto entries = reviewPins(e.w);
        for (auto &[b, text] : entries)
            notes->addItem(coords(b.lo, ", ") + "    " + text);
        notes->setVisible(!entries.empty());
        QObject::connect(notes, &QListWidget::itemActivated, &d, [&](QListWidgetItem *item) {
            d.accept();
            e.setSelection(entries[notes->row(item)].first);
            e.v->fit(false);
        });
        auto footer = new QHBoxLayout;
        l->addLayout(footer);
        auto note = new QLineEdit;
        note->setAccessibleName("Comment on selection");
        note->setPlaceholderText(e.w.selection ? "Comment on the current selection"
                                               : "Select a region in the editor to pin a comment");
        note->setEnabled(e.w.selection.has_value());
        footer->addWidget(note, 1);
        auto pin = button(footer, "Pin comment", [&] {
            if (!e.w.selection || note->text().trimmed().isEmpty())
                return;
            e.apply("Pin comment", [&] { pinReview(e.w, *e.w.selection, note->text()); });
            d.accept();
        });
        pin->setEnabled(false);
        QObject::connect(note, &QLineEdit::textChanged, &d, [=](QString text) {
            pin->setEnabled(note->isEnabled() && !text.trimmed().isEmpty());
        });
        QObject::connect(note, &QLineEdit::returnPressed, pin, &QPushButton::click);
        button(footer, "Close", [&] { d.reject(); });
        refresh(approvedRevision(e.w));
        if (!list->count() && entries.isEmpty())
            d.resize(d.width(), l->totalHeightForWidth(d.width()) + 20);
        d.exec();
    } catch (const std::exception &ex) {
        QMessageBox::warning(&e, "Revisions", ex.what());
    }
}
