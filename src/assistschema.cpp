#include "assistschema.h"
#include "assistgen.h"
#include <cmath>

namespace assist::schema {
Object integer(int lo, int hi) {
    return {{"type", "integer"}, {"minimum", lo}, {"maximum", hi}};
}
Object string(int max) {
    return {{"type", "string"}, {"minLength", 1}, {"maxLength", max}};
}
Object list(Object items, int min, int max) {
    return {{"type", "array"}, {"items", items}, {"minItems", min}, {"maxItems", max}};
}
Object choice(Array options) {
    return {{"type", "string"}, {"enum", options}};
}
Object object(Object properties, Array required) {
    Object result{{"type", "object"}, {"properties", properties}, {"additionalProperties", false}};
    if (!required.isEmpty())
        result["required"] = required;
    return result;
}
Object coordinate() {
    return list(integer(-30000000, 30000000), 3, 3);
}
Object region() {
    return {{"area", list(coordinate(), 2, 2)}, {"part", string(80)}};
}

namespace {
struct Spec {
    QString description;
    Object fields;
    Array required;
    bool scoped = true;
};

QString generationGuide() {
    QStringList sizes;
    for (auto [kind, size] : generationSizes.asKeyValueRange())
        sizes << kind + " " + coords(size.minimum, "x") + "/" + coords(size.standard, "x");
    return "Named design in an empty plot (front north, max 128 per axis). XYZ min/default: " +
           sizes.join(", ") +
           ". A one-layer plot uses default height except floor and roof. "
           "Floor replaces the bottom layer. Roof replaces its box and can rise above it. "
           "Use solid material and trim (pitched roof also accepts stairs). Styles include "
           "rustic, Japanese, Nordic, gothic, modern, desert, jungle and fantasy.";
}

const QMap<QString, Spec> &specs() {
    static const Object flag{{"type", "boolean"}};
    static const auto axis = choice({"x", "y", "z"});
    static const auto seed = integer(0, 1000000);
    static const auto material = string(120);
    static const auto point = coordinate();
    static const auto palette = list(material, 1, 62);
    static const QMap<QString, Spec> table{
        {"generate",
         {generationGuide(),
          {{"kind", choice(Array::fromStringList(generationSizes.keys()))},
           {"material", material},
           {"trim", material},
           {"variant", integer(0, 2)},
           {"seed", seed},
           {"name", string(80)},
           {"style", string()}},
          {"kind"}}},
        {"replace",
         {"Swap materials of the same shape. From may filter states, e.g. oak_stairs[facing=west]. "
          "To is a plain ID. Set linked to propagate matches in the source to oriented copies.",
          {{"from", material}, {"to", material}, {"linked", flag}},
          {"from", "to"}}},
        {"resize",
         {"Set the final length. For repeat mode specify fixed ends and bay width.",
          {{"axis", axis},
           {"length", integer(1, 8192)},
           {"mode", choice({"stretch", "repeat", "roof"})},
           {"fixedStart", integer(0, 8192)},
           {"fixedEnd", integer(0, 8192)},
           {"bay", integer(1, 8192)},
           {"centerLinked", flag}},
          {"axis", "length"}}},
        {"optimize",
         {"Target a cost reduction via substitution or reduce items by hollowing solids.",
          {{"metric", choice({"cost", "items"})},
           {"percent", integer(1, 90)},
           {"from", material},
           {"to", material},
           {"linked", flag}},
          {}}},
        {"district",
         {"Revise all of Waterfront. Absolute settings, odd street width.",
          {{"raise", integer(-4, 8)},
           {"street", integer(3, 11)},
           {"floors", integer(1, 4)},
           {"roof", choice({"spruce", "brick", "dark_prismarine", "deepslate_tile", "cherry"})}},
          {},
          false}},
        {"detail",
         {"Change an existing sign line (side defaults to front, line 1–4, plain text) or a stack count "
          "(zero-based slot, current item ID, new quantity). Find locations with read_region details=true.",
          {{"at", point},
           {"side", choice({"front", "back"})},
           {"line", integer(1, 4)},
           {"text", string(64)},
           {"slot", integer(0, 26)},
           {"item", material},
           {"quantity", integer(1, 99)}},
          {"at"},
          false}},
        {"draw",
         {"Place a state in a box (default), shape or at points. A line joins corners in order. "
          "Use points for paired doors or beds. Air erases design cells. Other replacements require "
          "overwrite. Name creates a part. Use part with linked=true to repeat edits inside a source.",
          {{"block", material},
           {"shape", choice({"box", "line", "cylinder", "ellipsoid"})},
           {"axis", axis},
           {"points", list(point, 1, 4096)},
           {"hollow", flag},
           {"linked", flag},
           {"overwrite", flag},
           {"name", string(80)}},
          {"block"}}},
        {"pattern",
         {"Stamp layers from origin. Layers increase Y, rows increase Z, characters increase X. "
          "A-Z, a-z, 0-9 index palette in order. Dot skips. Use air to erase. Name creates a part. "
          "Use part with linked=true to repeat edits inside a source.",
          {{"origin", point},
           {"part", string(80)},
           {"linked", flag},
           {"palette", palette},
           {"layers", list(list(string(128), 1, 128), 1, 128)},
           {"overwrite", flag},
           {"name", string(80)}},
          {"origin", "palette", "layers"},
          false}},
        {"copy",
         {"Copy a region to origin (new minimum) or repeat count times by offset. Mirror first, then "
          "rotate clockwise by quarter turns. Set linked to create or extend a source part.",
          {{"origin", point},
           {"offset", point},
           {"count", integer(1, 1024)},
           {"mirror", choice({"x", "z"})},
           {"turns", integer(0, 3)},
           {"linked", flag},
           {"name", string(80)}},
          {}}},
        {"transform",
         {"Move or reorient design blocks in place. Mirror first, then turns clockwise about Y, "
          "then offset or origin (new minimum). Uses any named pivot. Move entire linked regions.",
          {{"origin", point}, {"offset", point}, {"mirror", choice({"x", "z"})}, {"turns", integer(0, 3)}},
          {}}},
        {"radial",
         {"Repeat around a pivot in block centers (halves allowed). Count 2 or 4 includes the original. "
          "Defaults to four around Y. Linking requires Y.",
          {{"pivot", list(Object{{"type", "number"},
                                 {"minimum", -30000000},
                                 {"maximum", 30000000},
                                 {"multipleOf", 0.5}},
                          3, 3)},
           {"axis", axis},
           {"count", Object{{"enum", Array{2, 4}}}},
           {"linked", flag}},
          {"pivot"}}},
        {"mix",
         {"Weather one material using up to 9 same-shape palette IDs and optional positive weights. "
          "Use part with linked=true to repeat the same mix on copies.",
          {{"from", material},
           {"linked", flag},
           {"palette", list(material, 1, 9)},
           {"weights", list(integer(1, 1000000), 1, 9)},
           {"seed", seed}},
          {"from", "palette"}}},
        {"check",
         {"Check states and supports. Standalone ignores support outside the region.",
          {{"standalone", flag}},
          {}}},
        {"route",
         {"Trace between start and finish (feet) or use a saved route name such as A1.",
          {{"start", point}, {"finish", point}, {"name", string(80)}, {"doors", flag}, {"ladders", flag}},
          {}}}};
    return table;
}
QString describe(const Object &schema) {
    QString type = schema["type"].toString();
    if (schema.contains("enum")) {
        QStringList values;
        for (auto v : schema["enum"].toArray())
            values << v.toVariant().toString();
        return values.join(" | ");
    }
    if (type == "array") {
        int lo = schema["minItems"].toInt(), hi = schema["maxItems"].toInt();
        return (lo == hi ? QString::number(lo) : QString("%1–%2").arg(lo).arg(hi)) + " array elements";
    }
    if (type == "integer" || type == "number")
        return QString("%1 in [%2, %3]")
                   .arg(type)
                   .arg(schema["minimum"].toInt())
                   .arg(schema["maximum"].toInt()) +
               (type == "number" ? " in half steps" : "");
    if (type == "string")
        return "nonempty string up to " + QString::number(schema["maxLength"].toInt()) + " characters";
    return type;
}
void field(const QString &path, const QJsonValue &value, const Object &schema) {
    const auto type = schema["type"].toString();
    if (type.isEmpty() && schema.contains("enum") && schema["enum"].toArray().contains(value))
        return;
    if (type == "string" && value.isString() && !value.toString().trimmed().isEmpty() &&
        value.toString().size() <= schema["maxLength"].toInt(256) &&
        (!schema.contains("enum") || schema["enum"].toArray().contains(value)))
        return;
    if (type == "boolean" && value.isBool())
        return;
    if ((type == "integer" || type == "number") && value.isDouble() &&
        value.toDouble() >= schema["minimum"].toInt() && value.toDouble() <= schema["maximum"].toInt() &&
        std::fmod(value.toDouble(), schema["multipleOf"].toDouble(1)) == 0)
        return;
    if (type == "object" && value.isObject())
        return validate(value.toObject(), schema, path + ".");
    if (type == "array" && value.isArray()) {
        const auto array = value.toArray();
        if (array.size() >= schema["minItems"].toInt() && array.size() <= schema["maxItems"].toInt()) {
            const auto items = schema["items"].toObject();
            for (int i = 0; i < array.size(); ++i)
                field(path + "[" + QString::number(i) + "]", array.at(i), items);
            return;
        }
    }
    fail(path + " expects " + describe(schema) + ".");
}
} // namespace

QStringList operations() {
    return specs().keys();
}
Object operation(const QString &name) {
    auto entry = specs().constFind(name);
    if (entry == specs().cend())
        fail("Unknown operation. Choose " + operations().join(", ") + ".");
    auto fields = entry->fields;
    if (entry->scoped) {
        fields.insert("area", region()["area"]);
        fields.insert("part", region()["part"]);
    }
    fields["label"] = string();
    fields["op"] = choice({name});
    auto required = entry->required;
    required.prepend("op");
    auto result = object(fields, required);
    result["description"] = entry->description;
    return result;
}
Object steps() {
    // Advertise the union once. Repeating the point, area and shared fields for
    // every operation makes discovery much larger on every model turn.
    Object fields;
    for (const auto &name : operations()) {
        const auto props = operation(name)["properties"].toObject();
        for (auto it = props.begin(); it != props.end(); ++it) {
            // Copy and pattern have the general bounds for these fields.
            if ((name == "radial" && it.key() == "count") || (name == "mix" && it.key() == "palette"))
                continue;
            if (it.key() != "op" && fields.contains(it.key()) && fields.value(it.key()) != it.value())
                fail("Inconsistent step schema for " + it.key());
            fields[it.key()] = it.value();
        }
    }
    fields["op"] = choice(Array::fromStringList(operations()));
    return list(object(fields, {"op"}), 1, 12);
}
void validate(const Object &args, const Object &schema, const QString &path) {
    const auto properties = schema["properties"].toObject();
    for (auto k : schema["required"].toArray())
        if (!args.contains(k.toString()))
            fail("Missing " + path + k.toString() + ".");
    for (auto it = args.begin(); it != args.end(); ++it) {
        if (!properties.contains(it.key()) && schema["additionalProperties"].toBool())
            continue;
        if (!properties.contains(it.key()))
            fail("Unexpected " + path + it.key().left(80) +
                 ". Allowed fields: " + properties.keys().join(", ") + ".");
        field(path + it.key(), it.value(), properties.value(it.key()).toObject());
    }
    if (args.contains("part") && args.contains("area"))
        fail(path + "Choose either part or area.");
}
bool canIncludeCopies(const Object &step) {
    const auto op = step.value("op").toString();
    return op == "replace" || (op == "optimize" && step["metric"] != "items") ||
           ((op == "draw" || op == "pattern" || op == "mix") && step.contains("part") &&
            !step.contains("name"));
}
void validateStep(const Object &step) {
    auto op = step.value("op").toString();
    validate(step, operation(op));
    if (op == "district" && step.contains("street") && step["street"].toInt() % 2 == 0)
        fail("Choose an odd street width.");
    if (op == "detail") {
        bool sign = step.contains("text") || step.contains("line") || step.contains("side");
        bool stock = step.contains("slot") || step.contains("quantity") || step.contains("item");
        if (sign == stock || (sign && !(step.contains("text") && step.contains("line"))) ||
            (stock && !(step.contains("slot") && step.contains("quantity") && step.contains("item"))))
            fail("Use line and text with an optional side, or slot, item and quantity.");
    }
    if ((op == "draw" || op == "pattern" || op == "mix") && step["linked"].toBool() &&
        !canIncludeCopies(step))
        fail("To edit linked copies, give an existing source part and omit name.");
    if (op == "route") {
        if (step.contains("name")) {
            for (auto key : {"part", "area", "start", "finish"})
                if (step.contains(key))
                    fail("Use route name alone or give start and finish with an optional scope.");
        } else if (!step.contains("start") || !step.contains("finish"))
            fail("Give a saved route name or both start and finish at feet level.");
    }
}
} // namespace assist::schema
