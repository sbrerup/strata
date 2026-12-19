#include "installed.h"
#include <set>
#include "details.h"
#include "metadata.h"
#include "planning.h"
#include "site.h"

namespace {
QByteArray signature(const Tag &entity) {
    Tag objects = Tag::array();
    objects.list.push_back(entity);
    return objectKey(objects);
}

QByteArray identity(const Tag &entity) {
    Tag id;
    for (auto k : {"UUID", "uuid", "UUIDMost", "UUIDLeast"})
        if (entity.at(k).type)
            id[k] = entity.at(k);
    return id.fields.empty() ? QByteArray{} : encode(id);
}

QByteArray payload(Tag entity) {
    for (auto k : {"Pos", "pos", "block_pos", "TileX", "TileY", "TileZ"})
        entity.fields.erase(k);
    return signature(entity);
}

// Match *occurrences*, never erase by position. In particular a pair of displays
// sharing one anchor does not give us permission to delete both of them.
struct Index {
    const std::vector<Tag> &objects;
    QMultiHash<QByteArray, int> exact, ids, moved;
    Map<QList<int>> cells;
    QBitArray taken, hidden;
    explicit Index(const Tag &source) : objects(source.list), taken(objects.size()), hidden(objects.size()) {
        for (int i = 0; i < int(objects.size()); ++i) {
            const auto &obj = objects[i];
            auto p = entityCell(obj);
            if (!p)
                fail("Cannot match a survey object without a valid position.");
            exact.insert(signature(obj), i);
            auto id = identity(obj);
            if (!id.isEmpty())
                ids.insert(id, i);
            moved.insert(payload(obj), i);
            cells[*p].append(i);
        }
    }

    int first(const QList<int> &candidates, bool unique = false) const {
        int found = -1;
        for (int i : candidates) {
            if (taken.testBit(i))
                continue;
            if (found >= 0 && unique)
                return -1;
            if (found < 0 || i < found)
                found = i;
        }
        return found;
    }

    int identical(const Tag &obj) const {
        auto key = signature(obj);
        int i = first(ids.values(identity(obj)), true);
        return i >= 0 && signature(objects[i]) == key ? i : first(exact.values(key));
    }

    void reserve(int i, bool hide = false) {
        taken.setBit(i);
        hidden.setBit(i, hide);
    }
};

QString valueText(const Tag &tag) {
    switch (tag.type) {
    case 1:
    case 2:
    case 3:
    case 4:
        return QString::number(tag.num);
    case 5:
        return QString::number(std::bit_cast<float>(quint32(tag.num)), 'g', 8);
    case 6:
        return QString::number(tag.asDouble(), 'g', 15);
    case 8:
        return tag.str;
    case 9: {
        QStringList list;
        for (const auto &value : tag.list)
            list << valueText(value);
        return "[" + list.join(", ") + "]";
    }
    case 10: {
        QStringList fields;
        for (const auto &[name, value] : tag.fields)
            fields << name + "=" + valueText(value);
        return fields.join("  ");
    }
    default:
        return tag.bytes.toHex();
    }
}
} // namespace

Tag retainedSurveyEntities(const World &w, const Survey &site) {
    Tag retained = Tag::array();
    QHash<QByteArray, int> proposal;
    for (const auto &obj : w.entities.list)
        ++proposal[signature(obj)];
    for (const auto &obj : site.terrain.entities.list)
        if (--proposal[signature(obj)] < 0)
            retained.list.push_back(obj);
    return retained;
}

// Summarize changed fields in the inspector. Compare inventory slots by number,
// since adding an item may reorder every following entry in the serialized list.
QString changedDetails(const Tag &before, const Tag &after) {
    QStringList lines;
    auto compare = [&](const QString &field, const Tag &old, const Tag &now) {
        if (old == now)
            return;
        auto show = [](const Tag &data) { return data.type ? valueText(data) : QStringLiteral("Empty"); };
        lines << field + "    " + show(old) + "  →  " + show(now);
    };
    auto slotsByNumber = [](const Tag &list) {
        Tag contents;
        for (auto &item : list.list)
            contents["Slot " + QString::number(item.value("Slot"))] = item;
        return contents;
    };
    auto walk = [&](auto &self, const QString &prefix, const Tag &old, const Tag &now) -> void {
        std::set<QString> keys;
        for (auto &field : old.fields)
            keys.insert(field.first);
        for (auto &field : now.fields)
            keys.insert(field.first);
        for (auto &key : keys) {
            const auto &a = old.at(key), &b = now.at(key);
            if (a == b || key == "UUID")
                continue;
            if (key == "Items")
                self(self, prefix, slotsByNumber(a), slotsByNumber(b));
            else if (key == "messages" && a.list.size() == b.list.size())
                for (size_t i = 0; i < a.list.size(); ++i)
                    compare(prefix + "line " + QString::number(i + 1), a.list[i], b.list[i]);
            else if (a.type == 10 && b.type == 10)
                self(self, prefix + key + " · ", a, b);
            else
                compare(prefix + key, a, b);
        }
    };
    walk(walk, {}, before, after);
    return lines.join("\n");
}

QString describeDetail(const Tag &data) {
    if (!data.type)
        return "No object";
    QStringList fields;
    if (!data.text("id").isEmpty())
        fields << data.text("id").section(':', -1);
    auto remaining = data;
    for (auto k : {"id", "x", "y", "z"})
        remaining.fields.erase(k);
    for (auto k : {"Pos", "pos", "Rotation", "Facing", "facing", "text", "front_text", "back_text",
                   "equipment", "Items", "items", "Item", "item", "Pose"}) {
        if (data.at(k).type)
            fields << QString(k) + "=" + valueText(data.at(k));
        remaining.fields.erase(k);
    }
    if (!remaining.fields.empty())
        fields << valueText(remaining);
    return fields.join("  ·  ");
}

QString ObjectChange::instructions() const {
    QString text = ambiguous ? "Check identity and count. " : "";
    text += removal() ? "Remove " : "Replace ";
    text += QString("survey object #%1  ·  ").arg(index + 1) + describeDetail(incoming);
    if (!removal())
        text += "\nWith " + describeDetail(proposed);
    return text;
}

QByteArray ObjectChange::fingerprint() const {
    Tag task;
    task["Index"] = index;
    task["From"] = incoming;
    if (!removal())
        task["To"] = proposed;
    return QCryptographicHash::hash(encode(task), QCryptographicHash::Sha256);
}

Set compareInstallations(const World &design, const Tag &installed, SiteReview &review) {
    Set missing;
    Index previous(review.agreed.entities), live(review.incoming.entities), draft(design.entities);
    const auto &pairs = installed.list;
    QList<int> prior;
    for (const auto &pair : pairs) {
        const auto &obj = pair.at("Observed");
        int i = previous.identical(obj);
        if (i < 0 || !entityCell(pair.at("Design")) || signature(pair.at("Design")) != signature(obj))
            fail("The agreed installation record no longer matches its survey.");
        previous.reserve(i, true);
        prior << i;
    }

    // Reserve all unchanged context first, even when the import regenerated
    // UUIDs. A matching pre-existing site object never becomes an installation.
    for (int i = 0; i < int(previous.objects.size()); ++i) {
        if (previous.taken.testBit(i))
            continue;
        const auto &obj = previous.objects[i];
        int j = live.identical(obj);
        if (j < 0) {
            int retained = live.first(live.ids.values(identity(obj)), true);
            if (retained >= 0)
                live.reserve(retained);
            continue;
        }
        int k = draft.identical(obj);
        previous.reserve(i, k < 0);
        live.reserve(j, k < 0);
        if (k >= 0)
            draft.reserve(k);
    }

    // Relate the stable design side to this revision separately from the
    // survey side. A paste may replace every UUID. Reserve strong matches
    // across the entire revision before considering re-created objects.
    auto fromContext = draft.taken;
    QList<int> target(pairs.size(), -1);
    auto match = [&](auto find) {
        for (int i = 0; i < int(pairs.size()); ++i) {
            if (target[i] >= 0)
                continue;
            int k = find(pairs[i].at("Design"));
            if (k >= 0) {
                target[i] = k;
                draft.reserve(k);
            }
        }
    };
    match([&](const Tag &obj) { return draft.first(draft.ids.values(identity(obj)), true); });
    match([&](const Tag &obj) { return draft.identical(obj); });
    match([&](const Tag &obj) { return draft.first(draft.moved.values(payload(obj)), true); });
    match([&](const Tag &obj) { return draft.first(draft.cells[*entityCell(obj)], true); });

    // An exact installed target is already complete. Extra copies of that
    // target, or of its old version, still have to be accounted for below.
    QBitArray present(draft.objects.size());
    QHash<QByteArray, int> completed;
    for (int k = 0; k < int(draft.objects.size()); ++k) {
        if (fromContext.testBit(k))
            continue;
        const auto &wanted = draft.objects[k];
        int j = live.identical(wanted);
        if (j < 0)
            continue;
        live.reserve(j);
        present.setBit(k);
        completed[signature(wanted)] = k;
        Tag entry;
        entry["Design"] = wanted;
        entry["Observed"] = live.objects[j];
        review.installed.list.push_back(std::move(entry));
    }

    auto task = [&](const Tag &old, int j, int k, bool ambiguous) {
        Tag to = k < 0 ? Tag::scalar(0) : draft.objects[k];
        review.changes.append({old, live.objects[j], std::move(to), j, ambiguous});
        live.reserve(j, true);
        if (k >= 0)
            draft.reserve(k, true);
    };
    // First keep track of the exact old versions. A missing object with a
    // still-absent target needs manual review before any new placement.
    QList<int> sources(pairs.size(), -1);
    for (int i = 0; i < int(pairs.size()); ++i) {
        int j = live.identical(pairs[i].at("Observed"));
        if (j >= 0) {
            live.reserve(j);
            sources[i] = j;
        }
    }
    QHash<QByteArray, int> superseded;
    for (int i = 0; i < int(pairs.size()); ++i) {
        const auto &old = pairs[i].at("Observed");
        auto key = signature(old);
        superseded[key] = i;
        int k = target[i];
        bool done = k >= 0 && present.testBit(k);
        if (done && signature(draft.objects[k]) == key)
            previous.hidden.clearBit(prior[i]);
        int j = sources[i];
        bool uncertain = done || live.exact.count(key) > 1;
        if (j < 0) {
            j = live.first(live.ids.values(identity(old)), true);
            if (j < 0 && k >= 0 && !done) {
                // A partially executed move may leave a renewed UUID at
                // the wrong position. Never offer an extra additive paste.
                j = live.first(live.moved.values(payload(old)), true);
                uncertain |= j >= 0;
            }
            if (j < 0 && k >= 0 && !done) {
                for (int candidate : live.cells[*entityCell(old)])
                    if (!live.taken.testBit(candidate) &&
                        live.objects[candidate].text("id") == old.text("id")) {
                        j = candidate;
                        uncertain = true;
                        break;
                    }
            }
        }
        if (j >= 0)
            task(old, j, done ? -1 : k, uncertain);
        else if (k >= 0 && !done)
            missing.insert(*entityCell(draft.objects[k]));
    }
    for (int j = 0; j < int(live.objects.size()); ++j) {
        if (live.taken.testBit(j))
            continue;
        auto key = signature(live.objects[j]);
        if (superseded.contains(key))
            task(pairs[superseded.value(key)].at("Observed"), j, -1, true);
        else if (completed.contains(key))
            task(draft.objects[completed.value(key)], j, -1, true);
    }
    // Leave only ordinary site changes and additive work in the cell groups.
    auto gather = [&](const Index &index, int column) {
        for (int i = 0; i < int(index.objects.size()); ++i) {
            if (index.hidden.testBit(i))
                continue;
            const auto &obj = index.objects[i];
            review.furniture[*entityCell(obj)][column].list.push_back(obj);
        }
    };
    gather(previous, 0);
    gather(live, 1);
    gather(draft, 2);
    return missing;
}

World correctedSurveyCopy(const World &w) {
    const auto review = reconcileSite(w);
    if (!review.approved || review.changes.empty())
        fail("Approve the revised design and review the installed objects first.");
    auto site = siteContext(w);
    auto copy = metadata::snapshot(review.incoming);
    World replacements;
    QBitArray remove(copy.entities.list.size());
    for (const auto &d : review.cells) {
        if (d.change < 0)
            continue;
        const auto &change = review.changes[d.change];
        if (d.protectedCell || d.decision == Decision::Review)
            fail("Confirm every installed object change first.\n" + change.instructions());
        // A text-only change leaves the occupied space and the observed UUID
        // intact, even when another display shares the same attachment cell.
        if (change.incoming.text("id") == "minecraft:text_display" && change.proposed.at("text").type) {
            auto edited = change.incoming;
            edited["text"] = change.proposed.at("text");
            if (signature(edited) == signature(change.proposed)) {
                copy.entities.list[change.index] = std::move(edited);
                continue;
            }
        }
        remove.setBit(change.index);
        if (!change.removal())
            replacements.entities.list.push_back(change.proposed);
    }
    int index = 0;
    std::erase_if(copy.entities.list, [&](const Tag &) { return remove.testBit(index++); });
    auto check = surveyObjects(copy, replacements, deliveryBounds(replacements));
    for (const auto &[pos, group] : check.groups)
        if (!group[2].list.empty() && !check.additions.contains(pos))
            fail("Check for an occupied or unsupported replacement at " + coords(pos, ", ") + ".");
    validateSurveySupports(copy, replacements, site->protectedAreas);
    stampEntities(copy, replacements.entities, {}, false);
    copy.title += " · Corrected copy";
    copy.description = "Complete site copy · Approval " + review.approval + " · Survey " + review.snapshot;
    return copy;
}
