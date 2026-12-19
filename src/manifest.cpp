#include "phases.h"
#include "details.h"

namespace {
QString vectorText(const Tag &tag) {
    QStringList fields;
    for (const auto &v : tag.list)
        fields << QString::number(v.type == 6 ? v.asDouble() : std::bit_cast<float>(quint32(v.num)), 'g', 12);
    return fields.join(", ");
}

QString message(const Tag &tag) {
    if (tag.type == 8)
        return tag.str;
    QStringList format;
    if (tag.value("bold"))
        format << "bold";
    if (tag.value("italic"))
        format << "italic";
    if (!tag.text("color").isEmpty())
        format << tag.text("color");
    if (tag.at("extra").type || !tag.at("text").type)
        format << "rich text · see project";
    return tag.text("text") + (format.empty() ? QString() : " [" + format.join(", ") + "]");
}

QString describeObject(const Tag &obj) {
    QStringList info;
    for (QString field : {"Pos", "pos", "Rotation"}) {
        const auto &v = obj.at(field);
        if (!v.list.empty())
            info << field + " " + vectorText(v);
    }
    const auto &transform = obj.at("transformation");
    for (QString field : {"scale", "translation", "left_rotation", "right_rotation"}) {
        const auto &vector = transform.at(field);
        if (!vector.list.empty())
            info << field + " " + vectorText(vector);
    }
    if (!transform.list.empty())
        info << "Transform matrix · see project";
    if (obj.at("text").type)
        info << message(obj.at("text"));
    if (obj.at("block_state").type) {
        auto &data = obj.at("block_state");
        Props props;
        for (auto &[k, v] : data.at("Properties").fields)
            props.insert(k, v.str);
        info << state(data.text("Name"), props);
    }
    for (auto key : {"variant", "facing", "Facing", "ItemRotation", "item_rotation"}) {
        const auto &v = obj.at(key);
        if (v.type)
            info << QString(key) + " " + (v.type == 8 ? v.str : QString::number(v.num));
    }
    for (auto &[key, value] : obj.at("Pose").fields)
        info << key + " " + vectorText(value);
    if (obj.value("Small"))
        info << "Small";
    if (obj.value("ShowArms"))
        info << "Show arms";
    return info.join(" · ");
}
} // namespace

QList<Furnishing> furnishingTasks(const World &w, std::optional<Box> area, int limit) {
    QList<Furnishing> tasks;
    auto add = [&](Pos pos, QString category, QString item, QString note, int quantity = 1, int index = -1) {
        if (limit && tasks.size() >= limit)
            fail("Too many furnishing tasks. Choose a smaller region.");
        tasks.append(
            {pos, std::move(category), std::move(item), std::move(note), quantity, -1, {}, {}, index});
    };
    auto stock = [&](Pos pos, QString category, const Tag &item, QString where, int slot = -1) {
        if (item.text("id").isEmpty())
            return;
        if (item.at("components").type || item.at("tag").type)
            where += " · copy custom components from project";
        add(pos, category, item.text("id"), where, item.value("count", item.value("Count", 1)), slot);
    };
    for (auto &[key, chunk] : w.chunks)
        for (auto &[i, tile] : chunk->tiles) {
            Pos pos = key * 16 + local(i);
            if (area && !area->has(pos))
                continue;
            QString blockName = base(nameOf(chunk->cells[i]));
            for (auto side : {"front_text", "back_text"}) {
                auto &text = tile.at(side);
                if (!text.at("messages").type)
                    continue;
                QStringList lines;
                int line = 0;
                for (auto &entry : text.at("messages").list)
                    lines << QString::number(++line) + " “" + message(entry) + "”";
                QString format =
                    (side == QStringLiteral("front_text") ? "Front " : "Back ") + text.text("color");
                if (text.value("has_glowing_text"))
                    format += " glowing";
                if (tile.value("is_waxed"))
                    format += " waxed";
                add(pos, "Sign", blockName, format + " · " + lines.join("  "), 1,
                    side == QStringLiteral("front_text") ? 0 : 1);
            }
            QStringList patterns;
            for (auto &layer : tile.at("patterns").list)
                patterns << layer.text("color") + " " + layer.text("pattern");
            if (!patterns.empty())
                add(pos, "Banner", blockName, patterns.join(" → "));
            auto &contents = tile.at("Items").type ? tile.at("Items") : tile.at("items");
            for (const auto &item : contents.list) {
                int slot = item.value("Slot", item.value("slot"));
                stock(pos, "Stock", item, blockName + " · slot " + QString::number(slot), slot);
            }
            if (tile.at("LootTable").type || tile.at("loot_table").type)
                add(pos, "Check", blockName, "Loot table · verify contents on site");
        }
    for (auto &obj : w.entities.list) {
        auto pos = entityCell(obj);
        if (!pos)
            fail("A furnishing has no valid position. Check the imported entities before assigning phases.");
        if (area && !area->has(*pos))
            continue;
        auto type = obj.text("id");
        add(*pos, "Object", type, describeObject(obj));
        for (const auto &[slot, item] : obj.at("equipment").fields)
            stock(*pos, "Equipment", item, type + " · " + slot);
        if (!obj.at("equipment").type) {
            for (QString key : {"ArmorItems", "HandItems"}) {
                QStringList slotsByIndex = key == "ArmorItems" ? QStringList{"feet", "legs", "chest", "head"}
                                                               : QStringList{"mainhand", "offhand"};
                int i = 0;
                for (auto &item : obj.at(key).list)
                    stock(*pos, "Equipment", item, type + " · " + slotsByIndex.value(i++, key));
            }
        }
        for (auto key : {"Item", "item"})
            stock(*pos, "Display item", obj.at(key), type);
    }
    std::stable_sort(tasks.begin(), tasks.end(), [](const auto &a, const auto &b) {
        return std::tie(a.at.y, a.at.z, a.at.x) < std::tie(b.at.y, b.at.z, b.at.x);
    });
    return tasks;
}
