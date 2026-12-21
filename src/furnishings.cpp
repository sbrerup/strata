#include "furnishings.h"
#include "details.h"
#include "detailpanel.h"
#include "view.h"
#include "reconcile.h"
#include <glm/gtc/matrix_transform.hpp>
#include <glm/gtc/quaternion.hpp>

namespace {
constexpr V3 xAxis(1, 0, 0), yAxis(0, 1, 0), zAxis(0, 0, 1);
Mat move(V3 p) {
    return glm::translate(Mat(1), p);
}
Mat turn(float degrees, V3 axis = yAxis) {
    return glm::rotate(Mat(1), glm::radians(degrees), axis);
}
Mat scale(V3 amount) {
    return glm::scale(Mat(1), amount);
}
Mat facing(Id id) {
    auto p = stateDefaults(id);
    auto side = p.value("facing");
    float rotation = side == "west"    ? 90
                     : side == "north" ? 180
                     : side == "east"  ? 270
                                       : p.value("rotation").toInt() * 22.5f;
    return move({.5f, 0, .5f}) * turn(-rotation);
}
Face transformFace(Face face, const Mat &matrix) {
    for (auto &point : face.p)
        point = V3(matrix * glm::vec4(point, 1));
    auto normal = glm::cross(face.p[3] - face.p[0], face.p[1] - face.p[0]);
    face.normal = glm::length(normal) > 1e-8f ? glm::normalize(normal) : V3(0);
    return face;
}
// The local front points south, right is east and height is measured from the base.
Face quad(Mat m, V3 center, V3 right, V3 down, int texture, V2 origin = {}, V2 span = {1, 1}) {
    Face f;
    f.texture = texture;
    for (int i = 0; i < 4; i++) {
        V2 at(i == 1 || i == 2, i >= 2);
        f.p[i] = center + right * (at.x - .5f) + down * (at.y - .5f);
        f.uv[i] = origin + span * at;
    }
    return transformFace(f, m);
}
// Entity skins lay out each cuboid as four sides, with the top and bottom above them.
// Face order matches dirs. Omitting the UV origin stretches one texture over each side.
void box(Model &model, Mat m, V3 low, V3 high, int texture, V2 origin = {-1, -1}, V3 pixels = {},
         V2 sheet = {64, 64}) {
    static const V3 right[]{-zAxis, zAxis, xAxis, xAxis, xAxis, -xAxis};
    static const V3 down[]{-yAxis, -yAxis, zAxis, -zAxis, -yAxis, -yAxis};
    auto size = high - low;
    if (pixels == V3(0))
        pixels = size;
    float x = pixels.x, y = pixels.y, z = pixels.z;
    const V2 uv[]{{x + z, z}, {0, z}, {z, 0}, {x + z, 0}, {z, z}, {x + 2 * z, z}};
    const V2 span[]{{z, y}, {z, y}, {x, z}, {x, z}, {x, y}, {x, y}};
    for (int i = 0; i < 6; ++i) {
        auto center = (low + high + size * V3(dirs[i])) * .5f;
        bool skin = origin.x >= 0;
        model.faces.push_back(quad(m, center, right[i] * size, down[i] * size, texture,
                                   skin ? (origin + uv[i]) / sheet : V2(0), skin ? span[i] / sheet : V2(1)));
    }
}

float component(const Tag &list, size_t i, float fallback = 0) {
    if (i >= list.list.size())
        return fallback;
    const auto &v = list.list[i];
    float n = v.type == 5   ? std::bit_cast<float>(quint32(v.num))
              : v.type == 6 ? float(v.asDouble())
                            : float(v.num);
    return std::isfinite(n) ? n : fallback;
}
V3 vector3(const Tag &t, V3 fallback = {}) {
    return {component(t, 0, fallback.x), component(t, 1, fallback.y), component(t, 2, fallback.z)};
}
Mat rotation(const Tag &t) {
    glm::quat q(component(t, 3, 1), vector3(t));
    return glm::length(q) > 1e-6f ? glm::mat4_cast(glm::normalize(q)) : Mat(1);
}
Mat displayTransform(const Tag &t) {
    if (t.list.size() == 16) {
        Mat m(1);
        for (int i = 0; i < 16; ++i)
            m[i % 4][i / 4] = component(t, i);
        return m;
    }
    return move(vector3(t.at("translation"))) * rotation(t.at("left_rotation")) *
           scale(vector3(t.at("scale"), V3(1))) * rotation(t.at("right_rotation"));
}
} // namespace

bool specialBlock(Assets &a, Id id, Model &model) {
    const auto name = base(nameOf(id)).section(':', -1);
    auto m = facing(id) * scale(V3(1.f / 16));
    if (name.endsWith("_bed") && stateOptions(id).contains("part")) {
        // Clients with entity-rendered beds have no block model. Match the
        // nine-pixel height used by aiming, walking and placement checks.
        bool head = stateDefaults(id).value("part") == "head";
        int wood = a.texture("block/oak_planks");
        int white = a.texture("block/white_wool");
        int cover = a.texture("block/white_wool", dye(name.chopped(4)));
        float z = head ? 5 : -8;
        for (float x : {-8.f, 5.f})
            box(model, m, {x, 0, z}, {x + 3, 3, z + 3}, wood);
        box(model, m, {-8, 3, -8}, {8, 5, 8}, wood);
        box(model, m, {-8, 5, -8}, {8, 9, head ? 2.f : 8.f}, cover);
        if (head)
            box(model, m, {-8, 5, 2}, {8, 9, 8}, white);
    } else if (name.endsWith("_banner")) {
        bool wall = name.endsWith("_wall_banner");
        auto ink = dye(QString(name).remove("_wall_banner").remove("_banner"));
        auto wood = a.texture("block/oak_planks");
        auto cloth = a.texture("block/white_wool", ink);
        // A standing banner is 20 by 40 model pixels at two thirds block-model scale.
        auto clothFrame = m * move(wall ? V3(0, 16, -6) : V3(0, 30, 0)) * scale(V3(2.f / 3));
        if (!wall)
            box(model, m, {-2.f / 3, 0, -2.f / 3}, {2.f / 3, 30, 2.f / 3}, wood);
        box(model, clothFrame, {-10, -1, -1}, {10, 1, 1}, wood);
        box(model, clothFrame, {-10, -40, 1}, {10, 0, 2}, cloth);
    } else if (name.endsWith("_sign")) {
        // Older clients do not include the sign board in block model JSON.
        bool wall = name.contains("_wall_"), hanging = name.endsWith("_hanging_sign");
        auto wood = a.texture("block/" + QString(name).remove("_wall").remove("_hanging").remove("_sign") +
                              "_planks");
        if (hanging) {
            box(model, m, {-7, 0, -1}, {7, 10, 1}, wood);
            for (float x : {-5.f, 5.f})
                box(model, m, {x - .4f, 10, -.4f}, {x + .4f, 16, .4f}, wood);
        } else {
            if (!wall)
                box(model, m, {-.67f, 0, -.67f}, {.67f, 9.34f, .67f}, wood);
            box(model, m * move(wall ? V3(0, -5, -7) : V3(0)), {-8, 9.333f, -.667f}, {8, 17.333f, .667f},
                wood);
        }
    } else if (name == "chest" || name == "trapped_chest" || name == "ender_chest" ||
               name.endsWith("copper_chest")) {
        QString material = name == "chest" ? "normal" : name.section('_', 0, -2);
        if (name.endsWith("copper_chest")) {
            auto age = material.remove("waxed_").section('_', 0, 0);
            material = age == "copper" ? "copper" : "copper_" + age;
        }
        auto type = stateDefaults(id).value("type");
        bool left = type == "left", right = type == "right";
        if (left || right)
            material += "_" + type;
        int texture = a.texture("entity/chest/" + material);
        float lo = right ? -8 : -7, hi = left ? 8 : 7;
        box(model, m, {lo, 0, -7}, {hi, 10, 7}, texture, {0, 19});
        box(model, m, {lo, 9, -7}, {hi, 14, 7}, texture, {0, 0});
        box(model, m,
            {left    ? 7.f
             : right ? -8.f
                     : -1.f,
             7, 7},
            {left    ? 8.f
             : right ? -7.f
                     : 1.f,
             11, 8},
            texture, {0, 0});
    } else
        return false;
    return true;
}

namespace {
struct Builder {
    Assets &assets;
    Furnishings out;
    QHash<QByteArray, int> layers;
    QImage font;
    explicit Builder(Assets &a) : assets(a) {}
    void warn(const QString &warning) {
        if (!out.warnings.contains(warning))
            out.warnings << warning;
    }
    int decal(const QImage &image) {
        auto tex =
            image.scaled(Furnishings::width, Furnishings::height).convertToFormat(QImage::Format_RGBA8888);
        auto key = QCryptographicHash::hash(
            QByteArrayView(reinterpret_cast<const char *>(tex.constBits()), tex.sizeInBytes()),
            QCryptographicHash::Sha256);
        if (layers.contains(key))
            return layers.value(key);
        if (out.decals.size() >= 1024) {
            warn("Some text or banner patterns exceed the preview texture limit.");
            return 0;
        }
        out.decals.push_back(tex);
        return layers[key] = -int(out.decals.size());
    }
    void add(const Model &model, Mat m = Mat(1)) {
        for (auto &f : model.faces)
            out.surfaces.push_back({transformFace(f, m), model.bright, model.glass});
    }
    void tile(Pos p, Id id, const Tag &data);
    void entity(const Tag &e);
    void stand(const Tag &e, Mat m);
    void item(const Tag &stack, Mat m, bool bright = false, QString context = {});
    void attached(const Tag &e, bool painting);
    QImage text(const Tag &data, bool sign, bool hanging = false);
};
QColor textColor(QString name, QColor fallback) {
    static const QHash<QString, QColor> colors{
        {"black", "#000000"},     {"dark_blue", "#0000aa"},    {"dark_green", "#00aa00"},
        {"dark_aqua", "#00aaaa"}, {"dark_red", "#aa0000"},     {"dark_purple", "#aa00aa"},
        {"gold", "#ffaa00"},      {"gray", "#aaaaaa"},         {"dark_gray", "#555555"},
        {"blue", "#5555ff"},      {"green", "#55ff55"},        {"aqua", "#55ffff"},
        {"red", "#ff5555"},       {"light_purple", "#ff55ff"}, {"yellow", "#ffff55"},
        {"white", "#ffffff"}};
    return colors.value(name, name.startsWith('#') && QColor(name).isValid() ? QColor(name) : fallback);
}
QImage Builder::text(const Tag &data, bool sign, bool hanging) {
    auto base = sign ? dye(data.text("color").isEmpty() ? "black" : data.text("color")) : QColor(Qt::white);
    bool glow = sign && data.value("has_glowing_text");
    if (sign && !glow)
        base = base.darker(250);
    struct Row {
        QString text;
        QColor ink;
        bool bold, italic;
        int width = 0;
    };
    QList<Row> rows;
    auto line = [&](const Tag &t) {
        if (t.at("extra").type || t.at("translate").type || t.type == 9)
            warn("Complex text components may be incomplete.");
        QString value = t.type == 8 ? t.str : t.text("text");
        for (auto part : value.left(4096).split('\n')) {
            if (rows.size() >= (sign ? 4 : 32)) {
                warn("Long text is shortened in this preview.");
                break;
            }
            rows.append(Row{part.left(256), textColor(t.text("color"), base), bool(t.value("bold")),
                            bool(t.value("italic"))});
        }
    };
    if (sign) {
        for (auto &row : data.at("messages").list)
            line(row);
    } else
        line(data.at("text"));
    if (std::ranges::all_of(rows, [](const Row &r) { return r.text.isEmpty(); }))
        return {};
    if (font.isNull())
        font = QImage::fromData(assets.read("assets/minecraft/textures/font/ascii.png"))
                   .scaled(128, 128)
                   .convertToFormat(QImage::Format_ARGB32);
    auto glyph = [&](QChar c) {
        int n = c.unicode();
        return QRect((n % 16) * 8, (n / 16) * 8, 8, 8);
    };
    auto advance = [&](QChar c) {
        if (c == ' ')
            return 4;
        if (font.isNull() || c.unicode() < 32 || c.unicode() > 126)
            return 6;
        auto rect = glyph(c);
        for (int x = 7; x >= 0; --x)
            for (int y = 0; y < 8; ++y)
                if (qAlpha(font.pixel(rect.x() + x, rect.y() + y)))
                    return x + 2;
        return 4;
    };
    int width = 0;
    for (auto &row : rows) {
        for (auto c : row.text)
            row.width += advance(c) + row.bold;
        width = std::max(width, row.width);
    }
    int limit = sign ? hanging ? 60 : 90 : std::clamp(data.value("line_width", 200), 1, 256);
    if (width > limit)
        warn("Check text widths. Long lines may be clipped or wrapped by the client.");
    int step = sign ? 10 : 9;
    QImage canvas(sign ? (hanging ? 72 : 96) : std::min(width, 256) + 2,
                  sign ? (hanging ? 52 : 48) : rows.size() * step + 2, QImage::Format_ARGB32_Premultiplied);
    canvas.fill(sign ? 0u : unsigned(data.value("background", 0x40000000)));
    QPainter painter(&canvas);
    QFont alt(QStringList{"monospace", "Consolas"});
    alt.setPixelSize(8);
    painter.setFont(alt);
    int top = sign ? (canvas.height() - 40) / 2 + 1 : 1;
    for (auto &row : rows) {
        int x = (canvas.width() - row.width) / 2;
        if (!sign && data.text("alignment") == "left")
            x = 1;
        if (!sign && data.text("alignment") == "right")
            x = canvas.width() - row.width - 1;
        for (auto c : row.text) {
            if (c != ' ') {
                painter.save();
                painter.translate(x, top);
                if (row.italic)
                    painter.shear(-.2, 0);
                if (font.isNull() || c.unicode() < 32 || c.unicode() > 126) {
                    painter.setPen(row.ink);
                    painter.drawText(0, 7, QString(c));
                } else {
                    auto tile = font.copy(glyph(c));
                    auto stamp = [&](QColor ink, int x, int y) {
                        auto image = tile;
                        QPainter dye(&image);
                        dye.setCompositionMode(QPainter::CompositionMode_SourceIn);
                        dye.fillRect(image.rect(), ink);
                        dye.end();
                        painter.drawImage(x, y, image);
                    };
                    if (glow) {
                        auto outline = row.ink.lightness() < 40 ? QColor(Qt::white) : row.ink.darker(240);
                        for (auto delta : {QPoint(-1, 0), QPoint(1, 0), QPoint(0, -1), QPoint(0, 1)})
                            stamp(outline, delta.x(), delta.y());
                    }
                    if (!sign && data.value("shadow"))
                        stamp(row.ink.darker(300), 1, 1);
                    stamp(row.ink, 0, 0);
                    if (row.bold)
                        stamp(row.ink, 1, 0);
                }
                painter.restore();
            }
            x += advance(c) + row.bold;
        }
        top += step;
    }
    painter.end();
    return canvas;
}

void Builder::tile(Pos p, Id id, const Tag &data) {
    auto name = base(nameOf(id));
    bool sign = name.endsWith("_sign");
    if (!sign && (!name.endsWith("_banner") || data.at("patterns").list.empty()))
        return;
    auto front = V3(facing(id)[2]);
    for (int side : {1, -1}) {
        // Follow the largest outward surface of the chosen block model, including its
        // angled variants, so letters stay on the board through a palette change.
        const Face *panel = nullptr;
        float area = 0;
        for (const auto &f : assets.get(id).faces) {
            if (glm::dot(f.normal, front) * side < .95f)
                continue;
            float size = glm::length(glm::cross(f.p[1] - f.p[0], f.p[3] - f.p[0]));
            if (size > area) {
                area = size;
                panel = &f;
            }
        }
        if (!panel) {
            warn("A pack model has no matching text or banner surface.");
            continue;
        }
        auto &style = data.at(side > 0 ? "front_text" : "back_text");
        auto image = sign ? text(style, true, name.endsWith("_hanging_sign")) : banner(assets, id, data);
        if (image.isNull())
            continue;
        auto face = *panel;
        face.texture = decal(image);
        for (int i = 0; i < 4; i++) {
            face.p[i] += V3(p) + face.normal * .003f;
            face.uv[i] = V2(i == 1 || i == 2, i >= 2);
        }
        out.surfaces.push_back({face, bool(style.value("has_glowing_text")), sign});
    }
}
void Builder::item(const Tag &stack, Mat m, bool bright, QString context) {
    auto name = stack.text("id").section(':', -1);
    if (name.isEmpty() || name == "air")
        return;
    auto spec = assets.json("assets/minecraft/items/" + name + ".json")["model"].toObject();
    if (spec.contains("fallback"))
        spec = spec["fallback"].toObject();
    auto key = spec["model"].toString("item/" + name);
    auto model = assets.model(key);
    bool isBlock =
        blockRegistry().contains(name) && (key.section(':', -1).startsWith("block/") || model.isEmpty());
    if (!context.isEmpty() && context != "none") {
        auto cfg = model["display"].toObject()[context].toObject();
        auto vector = [&](QString field, V3 fallback) {
            auto values = cfg[field].toArray();
            if (values.size() != 3)
                return fallback;
            return V3(values.at(0).toDouble(), values.at(1).toDouble(), values.at(2).toDouble());
        };
        auto angles = vector("rotation", {});
        m *= turn(180) * move(vector("translation", {}) / 16.f) * turn(angles.x, xAxis) * turn(angles.y) *
             turn(angles.z, zAxis) * scale(vector("scale", V3(isBlock && context == "fixed" ? .5f : 1.f)));
    }
    if (isBlock) {
        add(assets.get(block(name)), m * move(V3(-.5f)));
        return;
    }
    auto tex = model["textures"].toObject()["layer0"].toString("item/" + name);
    if (stack.at("components").type || !model["elements"].toArray().isEmpty())
        warn("Check custom items, tints and equipment components in the client.");
    int layer = assets.texture(tex);
    // Generated items occupy one model pixel of depth. Fill the outline of opaque
    // texels too so a sideways apple or sword still has a visible edge.
    for (float side : {-.03125f, .03125f})
        out.surfaces.push_back({quad(m, {0, 0, side}, xAxis, -yAxis, layer), bright});
    auto &image = assets.textures[layer];
    auto opaque = [&](int x, int y) {
        constexpr int step = Assets::tileSize / 16;
        return x >= 0 && x < 16 && y >= 0 && y < 16 &&
               image.pixelColor(x * step + step / 2, y * step + step / 2).alpha() >= 128;
    };
    for (int y = 0; y < 16; ++y)
        for (int x = 0; x < 16; ++x) {
            if (!opaque(x, y))
                continue;
            for (auto d : {QPoint(1, 0), QPoint(-1, 0), QPoint(0, 1), QPoint(0, -1)}) {
                if (opaque(x + d.x(), y + d.y()))
                    continue;
                V3 center(x - 7.5f + d.x() * .5f, 7.5f - y - d.y() * .5f, 0);
                V3 edge(d.y(), d.x(), 0);
                out.surfaces.push_back({quad(m, center / 16.f, edge / 16.f, zAxis / 16.f, layer,
                                             V2(x + .5f, y + .5f) / 16.f, V2(0)),
                                        bright});
            }
        }
}

void Builder::stand(const Tag &e, Mat m) {
    m *= scale(V3(e.value("Small") ? 1.f / 32 : 1.f / 16));
    bool visible = !e.value("Invisible");
    auto &equip = e.at("equipment");
    int wood = assets.texture("entity/armorstand/armorstand");
    Model model;
    auto joint = [&](QString key, V3 pivot, V3 rest = V3(0)) {
        auto angles = vector3(e.at("Pose").at(key), rest);
        // Model pose angles use down for the local Y axis and north for positive Z.
        return m * move(pivot) * turn(-angles.z, zAxis) * turn(-angles.y) * turn(angles.x, xAxis);
    };
    auto armor = [&](QString slot, Mat frame, V3 low, V3 high, V2 uv, float padding = 1) {
        auto name = equip.at(slot).text("id").section(':', -1);
        if (name.isEmpty())
            return;
        auto material = name.section('_', 0, -2);
        if (material == "golden")
            material = "gold";
        if (material == "turtle")
            material = "turtle_scute";
        auto group = slot == "legs" ? "humanoid_leggings" : "humanoid";
        auto tex = assets.texture("entity/equipment/" + QString(group) + "/" + material);
        box(model, frame, low - padding, high + padding, tex, uv, high - low, {64, 32});
    };
    auto head = joint("Head", {0, 23, 0}), body = joint("Body", {0, 24, 0});
    if (visible) {
        if (!e.value("NoBasePlate"))
            box(model, m, {-6, 0, -6}, {6, 1, 6}, wood, {0, 32});
        box(model, head, {-1, 0, -1}, {1, 7, 1}, wood, {0, 0});
        box(model, body, {-6, -3, -1.5f}, {6, 0, 1.5f}, wood, {0, 26});
        box(model, body, {-4, -13, -1}, {4, -11, 1}, wood, {0, 48});
    }
    auto helmet = equip.at("head").text("id");
    if (helmet.endsWith("_helmet"))
        armor("head", head, {-4, 0, -4}, {4, 8, 4}, {0, 0});
    else if (!helmet.isEmpty())
        item(equip.at("head"), head * move({0, 4, 0}) * scale(V3(10)));
    armor("chest", body, {-4, -12, -2}, {4, 0, 2}, {16, 16});
    armor("legs", body, {-4, -12, -2}, {4, 0, 2}, {16, 16}, .5f);
    for (float s : {-1.f, 1.f}) {
        bool right = s < 0;
        auto arm =
            joint(right ? "RightArm" : "LeftArm", {s * 5, 22, 0}, right ? V3(-15, 0, 10) : V3(-10, 0, -10));
        auto leg =
            joint(right ? "RightLeg" : "LeftLeg", {s * 1.9f, 12, 0}, right ? V3(1, 0, 1) : V3(-1, 0, -1));
        if (visible) {
            box(model, body, {s * 2 - 1, -11, -1}, {s * 2 + 1, -3, 1}, wood, right ? V2(32, 16) : V2(40, 16));
            box(model, leg, {-1, -11, -1}, {1, 0, 1}, wood, right ? V2(8, 0) : V2(24, 0));
            if (e.value("ShowArms"))
                box(model, arm, {-1, -10, -1}, {1, 2, 1}, wood, right ? V2(24, 0) : V2(8, 0));
        }
        armor("chest", arm, {-2, -10, -2}, {2, 2, 2}, {40, 16});
        armor("legs", leg, {-2, -12, -2}, {2, 0, 2}, {0, 16}, .5f);
        armor("feet", leg, {-2, -12, -2}, {2, 0, 2}, {0, 16});
        item(equip.at(right ? "mainhand" : "offhand"), arm * move({0, -9, 2}) * turn(s * 55) * scale(V3(9)));
    }
    add(model);
}

void Builder::attached(const Tag &e, bool painting) {
    auto n = entityNormal(e);
    auto bounds = entityFootprint(e);
    if (n == Pos(0) || !bounds.valid()) {
        warn("An attached object has an unknown facing or anchor.");
        return;
    }
    auto center = (V3(bounds.lo) + V3(bounds.hi) + 1.f) * .5f - V3(n) * .46875f;
    auto m = move(center) * turn(n.x ? n.x * 90.f : n.z < 0 ? 180.f : 0.f) * turn(-n.y * 90.f, xAxis);
    Model model;
    int wood = assets.texture("block/oak_planks");
    if (painting) {
        V3 size = bounds.size();
        float w = std::max(size.x, size.z), h = size.y;
        box(model, m, {-.5f * w, -.5f * h, -.03125f}, {.5f * w, .5f * h, .03125f}, wood);
        int art = assets.texture("painting/" + e.text("variant").section(':', -1));
        out.surfaces.push_back({quad(m, {0, 0, .033f}, xAxis * w, -yAxis * h, art)});
    } else {
        bool bright = e.text("id").endsWith("glow_item_frame");
        if (!e.value("Invisible")) {
            int backing = assets.texture(bright ? "block/glow_item_frame" : "block/item_frame");
            box(model, m, {-.375f, -.375f, -.03125f}, {.375f, .375f, .010f}, backing);
            for (float side : {-1.f, 1.f}) {
                auto frame = m * turn(side > 0 ? 0 : 180, zAxis);
                box(model, frame, {-.375f, .3125f, -.03125f}, {.375f, .375f, .03125f}, wood);
                box(model, frame, {.3125f, -.3125f, -.03125f}, {.375f, .3125f, .03125f}, wood);
            }
        }
        auto itemTransform =
            m * move({0, 0, .032f}) * turn(-45.f * e.value("ItemRotation"), zAxis) * scale(V3(.5f));
        item(e.at(e.at("Item").type ? "Item" : "item"), itemTransform, bright, "fixed");
    }
    add(model);
}

void Builder::entity(const Tag &e) {
    auto type = e.text("id").section(':', -1);
    auto angles = vector3(e.at("Rotation"));
    auto position = vector3(e.at(e.at("Pos").type ? "Pos" : "pos"));
    auto m = move(position) * turn(-angles.x) * turn(angles.y, xAxis);
    if (type == "armor_stand")
        stand(e, m);
    else if (type == "painting" || type == "item_frame" || type == "glow_item_frame")
        attached(e, type == "painting");
    else if (type.endsWith("_display")) {
        m *= displayTransform(e.at("transformation"));
        if (!e.text("billboard").isEmpty() && e.text("billboard") != "fixed")
            warn("Billboards use their fixed orientation in this preview.");
        if (type == "item_display")
            item(e.at("item"), m, false, e.text("item_display"));
        else if (type == "block_display") {
            auto &stateTag = e.at("block_state");
            Props props;
            for (auto &[key, val] : stateTag.at("Properties").fields)
                props[key] = val.str;
            auto name = stateTag.text("Name");
            if (name.isEmpty()) {
                warn("A display is missing its block state.");
                return;
            }
            add(assets.get(block(state(name, props))), m);
        } else if (type == "text_display") {
            auto image = text(e, false);
            if (image.isNull())
                return;
            // Java text displays use one fortieth of a block per font pixel.
            float h = image.height() * .025f;
            out.surfaces.push_back(
                {quad(m, {0, h * .5f, 0}, xAxis * (image.width() * .025f), -yAxis * h, decal(image)), false,
                 true});
        }
    } else
        warn("Some object types have no 3D preview. Enable object labels to locate them.");
}
} // namespace

Furnishings buildFurnishings(const View &view) {
    Box area(Pos(-30000000), Pos(30000000));
    if (view.cut)
        area.hi.y = view.planeOrigin.y;
    return buildFurnishings(view.w, view.assets, view.showTerrain ? view.survey.get() : nullptr, area);
}

Furnishings buildFurnishings(const World &design, Assets &assets, const Survey *site, Box area) {
    Builder builder(assets);
    auto append = [&](const World &world, bool survey) {
        for (auto &[key, chunk] : world.chunks)
            for (auto &[i, tile] : chunk->tiles) {
                Pos p = key * 16 + local(i);
                if (area.has(p) && (!survey || (!design.get(p) && siteBlock(design, site, p))))
                    builder.tile(p, chunk->cells[i], tile);
            }
        Tag retained;
        bool filter = survey && !world.entities.list.empty() && !design.entities.list.empty();
        if (filter)
            retained = retainedSurveyEntities(design, *site);
        const auto &objects = filter ? retained : world.entities;
        for (auto &e : objects.list) {
            auto p = entityCell(e);
            if (!p || !area.has(*p))
                continue;
            try {
                builder.entity(e);
            } catch (const std::exception &) {
                builder.warn("Some objects could not be rendered. Verify their model and block state.");
            }
        }
    };
    if (site)
        append(site->terrain, true);
    append(design, false);
    return std::move(builder.out);
}
