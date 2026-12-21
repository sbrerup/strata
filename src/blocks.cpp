#include "blocks.h"
#include "detailpanel.h"
#include "furnishings.h"
#include "placement.h"
#include "player.h"
#include <glm/gtc/matrix_transform.hpp>
#ifdef Q_OS_WIN
// Launchers keep their files in the roaming profile on Windows.
static QString roaming(const QString &name) {
    const auto fallback = QDir::homePath() + "/AppData/Roaming";
    return QDir::fromNativeSeparators(qEnvironmentVariable("APPDATA", fallback)) + "/" + name;
}
QString prism() {
    return roaming("PrismLauncher");
}
static QString minecraft() {
    return roaming(".minecraft");
}
#else
QString prism() {
    return QDir::homePath() + "/.local/share/PrismLauncher";
}
static QString minecraft() {
    return QDir::homePath() + "/.minecraft";
}
#endif
QString instanceDir() {
    QDir dir(prism() + "/instances");
    QString newest;
    for (auto d : dir.entryList(QDir::Dirs | QDir::NoDotAndDotDot, QDir::Time))
        for (auto game : {"/minecraft", "/.minecraft"}) {
            auto path = dir.filePath(d + game);
            if (QDir(path + "/config/axiom").exists() || QDir(path + "/schematics").exists())
                return path;
            if (newest.isEmpty() && QDir(path).exists())
                newest = path;
        }
    // Neither mod has run yet. Use an installation that exists.
    return newest.isEmpty() || QDir(minecraft()).exists() ? minecraft() : newest;
}
QString pretty(Id id) {
    auto words = base(nameOf(id)).section(':', -1).split('_');
    for (auto &word : words)
        if (!word.isEmpty())
            word[0] = word[0].toUpper();
    return words.join(' ');
}
Assets::Assets() {
    QStringList paths;
    paths << qEnvironmentVariable("STRATA_CLIENT");
    for (QString root : {prism() + "/libraries/com/mojang/minecraft", minecraft() + "/versions"}) {
        QDir dir(root);
        for (auto d : dir.entryList(QDir::Dirs | QDir::NoDotAndDotDot, QDir::Time))
            paths << dir.filePath(d + "/minecraft-" + d + "-client.jar")
                  << dir.filePath(d + "/" + d + ".jar");
    }
    for (auto path : paths)
        if (!path.isEmpty() && (jar = zip_open(path.toUtf8(), ZIP_RDONLY, nullptr)))
            break;
    version = json("version.json")["id"].toString();
    registry = blockRegistry();
    QStringList first =
        QString("grass_block dirt stone cobblestone stone_bricks oak_planks spruce_planks birch_planks "
                "dark_oak_planks cherry_planks oak_log spruce_log birch_log dark_oak_log cherry_log "
                "oak_leaves spruce_leaves birch_leaves cherry_leaves moss_block sand sandstone bricks "
                "terracotta red_sandstone smooth_stone andesite diorite granite deepslate glass "
                "white_concrete quartz_block calcite snow_block copper_block exposed_copper weathered_copper "
                "oxidized_copper prismarine emerald_block diamond_block gold_block iron_block coal_block "
                "sea_lantern glowstone bookshelf crafting_table barrel obsidian netherrack nether_bricks "
                "blackstone end_stone water lava lantern torch poppy")
            .split(' ');
    QSet<QString> skip{"air", "cave_air", "void_air", "moving_piston"};
    for (QString n : first + registry.keys())
        if (!skip.contains(n) && registry.contains(n)) {
            catalog << block(n);
            skip.insert(n);
        }
    textures.reserve(capacity);
}
Assets::~Assets() {
    if (jar)
        zip_close(jar);
    if (pack)
        zip_close(pack);
}
void Assets::setPack(const QString &path) {
    zip_t *next = nullptr;
    QString digest;
    if (!path.isEmpty()) {
        QFile source(path);
        QCryptographicHash sha(QCryptographicHash::Sha256);
        if (!source.open(QIODevice::ReadOnly) || !sha.addData(&source))
            fail("Cannot read the resource pack.");
        digest = QString::fromLatin1(sha.result().toHex());
        next = zip_open(path.toUtf8(), ZIP_RDONLY, nullptr);
        if (!next || zip_name_locate(next, "pack.mcmeta", 0) < 0) {
            if (next)
                zip_close(next);
            fail("Choose a resource pack ZIP with pack.mcmeta at its root.");
        }
    }
    if (pack)
        zip_close(pack);
    pack = next;
    packPath = path;
    packHash = digest;
    models.clear();
    loaded.clear();
    textureIds.clear();
    textures.clear();
    icons.clear();
    full = false;
    ++generation;
}
QByteArray Assets::read(QString file) {
    auto archive =
        pack && file.startsWith("assets/") && zip_name_locate(pack, file.toUtf8(), 0) >= 0 ? pack : jar;
    if (!archive)
        return {};
    zip_stat_t info;
    if (zip_stat(archive, file.toUtf8(), 0, &info) || info.size > 8000000)
        return {};
    auto handle = zip_fopen_index(archive, info.index, 0);
    if (!handle)
        return {};
    QByteArray data(info.size, Qt::Uninitialized);
    auto n = zip_fread(handle, data.data(), info.size);
    zip_fclose(handle);
    if (n < 0)
        return {};
    data.resize(n);
    return data;
}
QJsonObject Assets::json(QString file) {
    return QJsonDocument::fromJson(read(file)).object();
}
QJsonObject Assets::options(Id id) const {
    return stateOptions(id);
}
Props Assets::defaults(Id id) const {
    return stateDefaults(id);
}
static QString resource(QString category, QString key) {
    auto space = key.contains(':') ? key.section(':', 0, 0) : "minecraft";
    return "assets/" + space + "/" + category + "/" + key.section(':', -1);
}
QJsonObject Assets::model(QString key, int depth) {
    if (models.contains(key))
        return models.value(key);
    if (depth > 10)
        return {};
    auto obj = json(resource("models", key) + ".json");
    auto parent = obj["parent"].toString();
    if (!parent.isEmpty()) {
        auto root = model(parent, depth + 1);
        auto tex = root["textures"].toObject(), extra = obj["textures"].toObject();
        for (auto it = extra.begin(); it != extra.end(); ++it)
            tex[it.key()] = it.value();
        obj["textures"] = tex;
        if (!obj.contains("elements"))
            obj["elements"] = root.value("elements");
        if (!obj.contains("display"))
            obj["display"] = root.value("display");
    }
    models.insert(key, obj);
    return obj;
}
// A headless client may have no game installation. Keep families recognizable
// in previews and in the reference-image picker. These are approximate
// swatches, used only when a local model texture is unavailable.
static QColor swatch(const QString &name) {
    if (name.contains("glass"))
        return name.contains("_stained_glass") ? dye(name.section("_stained_glass", 0, 0))
                                               : QColor("#a8e8f4");
    for (auto suffix : {"_wool", "_carpet", "_concrete", "_concrete_powder", "_terracotta", "_bed"})
        if (name.endsWith(suffix)) {
            auto c = dye(name.chopped(qstrlen(suffix)));
            if (name.endsWith("_terracotta"))
                return QColor((c.red() * 2 + 170) / 3, (c.green() * 2 + 95) / 3, (c.blue() * 2 + 65) / 3);
            return c;
        }
    // Test specific names first, e.g. dark oak before oak, blackstone before stone.
    static constexpr std::pair<const char *, QRgb> colors[]{
        {"cherry_leaves", 0xf3aec4},
        {"leaves", 0x659947},
        {"pale_oak", 0xe9e1d4},
        {"dark_oak", 0x654128},
        {"oak", 0xc39560},
        {"spruce", 0x92613a},
        {"birch", 0xf4de9f},
        {"acacia", 0xc66741},
        {"cherry", 0xf1b6b5},
        {"mangrove", 0x9b483b},
        {"jungle", 0xb7825b},
        {"warped", 0x2d8879},
        {"crimson", 0x953c58},
        {"bamboo", 0xd3c558},
        {"barrel", 0x956637},
        {"chest", 0xc78842},
        {"ladder", 0xba884d},
        {"bookshelf", 0x995d37},
        {"crafting", 0x976331},
        {"oxidized", 0x54b49a},
        {"weathered", 0x73a586},
        {"exposed", 0xa68065},
        {"copper", 0xd37c52},
        {"sea_lantern", 0xc3ebd9},
        {"soul_", 0x5cf5ed},
        {"lantern", 0xffb439},
        {"torch", 0xffc965},
        {"glowstone", 0xeac079},
        {"lava", 0xff7b0b},
        {"water_still", 0xf1faff},
        {"granite", 0xb9806e},
        {"quartz", 0xeee8df},
        {"calcite", 0xe8e8e4},
        {"snow", 0xfbfcff},
        {"iron", 0xc3c6c8},
        {"gold", 0xffdb44},
        {"diamond", 0x52dfdd},
        {"emerald", 0x2ac580},
        {"coal", 0x343338},
        {"lapis", 0x295ab5},
        {"obsidian", 0x36304c},
        {"amethyst", 0xa17bc3},
        {"dark_prismarine", 0x32605b},
        {"prismarine", 0x76baae},
        {"purpur", 0xc38cc3},
        {"mossy", 0x84916f},
        {"grass", 0x88af50},
        {"moss", 0x6a9241},
        {"fern", 0x579353},
        {"mud", 0x8c6653},
        {"dirt", 0x8c5f3d},
        {"red_sand", 0xd67538},
        {"sand", 0xf0dda0},
        {"nether", 0x663240},
        {"blackstone", 0x40394a},
        {"deepslate", 0x535363},
        {"basalt", 0x585664},
        {"end_stone", 0xe6e1ab},
        {"stone", 0x949696},
        {"andesite", 0x969da4},
        {"diorite", 0xd0d0d2},
        {"gravel", 0x988d8b},
        {"tuff", 0x717e72},
        {"brick", 0xb8644f},
        {"terracotta", 0xb56746},
    };
    for (auto [part, rgb] : colors)
        if (name.contains(QLatin1StringView(part)))
            return QColor::fromRgb(rgb);
    return QColor::fromHsv(qHash(name, 0) % 360, 75, 182);
}

int Assets::texture(QString key, QColor color) {
    QString ref = key + color.name();
    if (textureIds.contains(ref))
        return textureIds.value(ref);
    if (textures.size() >= capacity) {
        full = true;
        return 0;
    }
    QImage im = QImage::fromData(read(resource("textures", key) + ".png"));
    auto path = key.section(':', -1);
    if (im.isNull()) {
        im = QImage(16, 16, QImage::Format_ARGB32);
        const auto name = path.section('/', -1);
        const auto swatchColor = swatch(name);
        bool glass = path.startsWith("block/") && path.contains("glass");
        const bool brick = name.contains("brick"), planks = name.endsWith("_planks");
        const bool log = name.endsWith("_log") || name.endsWith("_wood");
        for (int y = 0; y < 16; y++)
            for (int x = 0; x < 16; x++) {
                auto c = swatchColor;
                if (glass)
                    c.setAlpha(!x || !y || x == 15 || y == 15 ? 200 : 56);
                int shade = 100 + (x * 19 + y * 11 + x * y * 3) % 14;
                if ((brick || planks) && !(y % 4))
                    shade += 25;
                if (brick && !((x + y / 4 * 4) % 8))
                    shade += 25;
                if (log)
                    shade += (name.startsWith("stripped_") ? 0 : 25) + (x * 7) % 15;
                if (name.startsWith("flowering_") && (x * 17 + y * 5) % 11 < 2)
                    c = QColor("#e994c5");
                im.setPixelColor(x, y, c.darker(shade));
            }
    }
    if (im.height() > im.width() && (path.startsWith("block/") || path.startsWith("item/")))
        im = im.copy(0, 0, im.width(), im.width());
    im = im.scaled(tileSize, tileSize).convertToFormat(QImage::Format_RGBA8888);
    if (color != Qt::white || path == "block/glass" || path == "block/water_still")
        for (int y = 0; y < tileSize; y++)
            for (int x = 0; x < tileSize; x++) {
                auto c = im.pixelColor(x, y);
                int a = c.alpha();
                if (path == "block/glass" && a == 0) {
                    c = QColor("#a8e8f4");
                    a = 44;
                }
                if (path == "block/water_still")
                    a = 205;
                im.setPixelColor(x, y,
                                 QColor(c.red() * color.red() / 255, c.green() * color.green() / 255,
                                        c.blue() * color.blue() / 255, a));
            }
    int id = textures.size();
    textures.push_back(im);
    textureIds[ref] = id;
    return id;
}
static const QStringList faces = {"east", "west", "up", "down", "south", "north"};
static const V3 rightVec[] = {{0, 0, -1}, {0, 0, 1}, {1, 0, 0}, {1, 0, 0}, {1, 0, 0}, {-1, 0, 0}};
static const V3 downVec[] = {{0, -1, 0}, {0, -1, 0}, {0, 0, 1}, {0, 0, -1}, {0, -1, 0}, {0, -1, 0}};
static V3 vec(QJsonArray a) {
    return V3(a.at(0).toDouble(), a.at(1).toDouble(), a.at(2).toDouble()) / 16.f;
}
static bool matches(QJsonObject cond, const Props &props) {
    for (auto it = cond.begin(); it != cond.end(); ++it) {
        if (it.key() == "OR" || it.key() == "AND") {
            bool any = false, all = true;
            for (auto item : it.value().toArray()) {
                bool ok = matches(item.toObject(), props);
                any |= ok;
                all &= ok;
            }
            if (!(it.key() == "OR" ? any : all))
                return false;
        } else if (!it.value().toString().split('|').contains(props.value(it.key())))
            return false;
    }
    return true;
}
const Model &Assets::get(Id id) {
    if (id >= loaded.size())
        loaded.resize(id + 1);
    auto &m = loaded[id];
    if (id && m.faces.empty())
        m = make(id);
    return m;
}
Model Assets::make(Id id) {
    Model m;
    auto n = base(nameOf(id)).section(':', -1);
    auto props = defaults(id);
    m.glass = n.contains("glass") || n == "water" || n == "ice" || n == "slime_block" || n == "honey_block";
    m.emission = emission(id);
    m.bright = m.emission >= 10;
    auto spec = json("assets/minecraft/blockstates/" + n + ".json");
    auto variants = spec["variants"].toObject();
    QList<QJsonValue> parts;
    for (auto it = variants.begin(); it != variants.end(); ++it) {
        bool ok = true;
        for (auto kv : it.key().split(',', Qt::SkipEmptyParts))
            if (props.value(kv.section('=', 0, 0)) != kv.section('=', 1))
                ok = false;
        if (ok) {
            parts << it.value();
            break;
        }
    }
    if (parts.empty() && !variants.empty())
        parts << variants.begin().value();
    for (auto part : spec["multipart"].toArray()) {
        auto obj = part.toObject();
        if (matches(obj["when"].toObject(), props))
            parts << obj["apply"];
    }
    auto build = [&](QJsonObject element, QJsonObject tex, glm::mat3 rot) {
        V3 a = vec(element["from"].toArray()), b = vec(element["to"].toArray()), size = b - a;
        if (a == V3(0) && b == V3(1) && !m.glass && !n.contains("leaves"))
            m.solid = true;
        auto rotation = element["rotation"].toObject();
        V3 pivot = vec(rotation["origin"].toArray());
        glm::mat3 localRot(1);
        if (!rotation.empty()) {
            int k = QString("xyz").indexOf(rotation["axis"].toString());
            if (k >= 0 && k < 3)
                localRot = glm::mat3(glm::rotate(
                    glm::mat4(1), glm::radians(float(rotation["angle"].toDouble())), V3(dirs[k * 2])));
        }
        auto f = element["faces"].toObject();
        // Cache each visible element's bounds while its transform is available.
        // Keep a small pick target for flat decals and snap 90° roundoff so
        // shared edges do not flicker between cells. Ignore decorative overhang.
        if (!m.solid && !f.isEmpty() && m.pickBoxes.size() <= 64) {
            const auto center = rot * (localRot * ((a + b) * .5f - pivot) + pivot - .5f) + .5f;
            auto axes = rot * localRot;
            V3 extent(0);
            for (int k = 0; k < 3; ++k)
                extent += glm::abs(axes[k] * size[k]) * .5f;
            extent = glm::max(extent, V3(1.f / 32));
            auto snap = [](V3 p) { return glm::clamp(glm::round(p * 65536.f) / 65536.f, V3(0), V3(1)); };
            BlockBox box{snap(center - extent), snap(center + extent)};
            if (glm::all(glm::greaterThan(box.hi, box.lo)))
                m.pickBoxes.push_back(box);
        }
        for (int i = 0; i < 6; i++)
            if (f.contains(faces[i])) {
                auto info = f[faces[i]].toObject();
                // Newer client models may end a texture alias chain with
                // a sprite descriptor, including glass panes and wire.
                QJsonValue ref = info.value("texture");
                if (ref.isString() && tex.contains(ref.toString()))
                    ref = tex.value(ref.toString()); // Heavy core uses a bare alias.
                for (int j = 0; j < 10 && ref.toString().startsWith('#'); ++j)
                    ref = tex.value(ref.toString().mid(1));
                const auto sprite = ref.toObject();
                auto key = ref.isString() ? ref.toString() : sprite.value("sprite").toString();
                if (sprite.value("force_translucent").toBool()) {
                    m.glass = true;
                    m.solid = false;
                }
                QColor tint = Qt::white;
                if (info.contains("tintindex")) {
                    tint = QColor(n.contains("spruce")   ? "#6ca487"
                                  : n.contains("birch")  ? "#acc85c"
                                  : n.contains("leaves") ? "#78ba47"
                                                         : "#94d555");
                    if (n.contains("redstone"))
                        tint = QColor("#d32f19");
                }
                if (n == "water")
                    tint = QColor("#429bf4");
                Face face;
                face.texture = texture(key, tint);
                V3 u = rightVec[i], v = downVec[i], normal = dirs[i];
                face.normal = rot * localRot * normal;
                if (info.contains("cullface"))
                    for (int j = 0; j < 6; j++)
                        if (glm::dot(face.normal, V3(dirs[j])) > .99)
                            face.cull = j;
                V3 tl = (a + b + size * (normal - u - v)) * .5f;
                V2 start(glm::dot(tl - .5f, u) + .5f, glm::dot(tl - .5f, v) + .5f);
                V2 end = start + V2(glm::length(size * u), glm::length(size * v));
                auto uv = info["uv"].toArray();
                if (uv.size() == 4) {
                    start = V2(uv[0].toDouble(), uv[1].toDouble()) / 16.f;
                    end = V2(uv[2].toDouble(), uv[3].toDouble()) / 16.f;
                }
                int turn = (info["rotation"].toInt() / 90 % 4 + 4) % 4;
                for (int j = 0; j < 4; ++j) {
                    V3 point = tl + size * (u * float(j == 1 || j == 2) + v * float(j >= 2));
                    face.p[j] = rot * (localRot * (point - pivot) + pivot - .5f) + .5f;
                    face.uv[(j + turn) % 4] = {j == 1 || j == 2 ? end.x : start.x, j >= 2 ? end.y : start.y};
                }
                m.faces.push_back(face);
            }
    };
    for (auto item : parts) {
        auto cfg = item.isArray() ? item.toArray().first().toObject() : item.toObject();
        auto obj = model(cfg["model"].toString());
        auto tex = obj["textures"].toObject();
        auto r = glm::rotate(glm::mat4(1), glm::radians(float(-cfg["y"].toInt())), V3(0, 1, 0));
        r = glm::rotate(r, glm::radians(float(-cfg["x"].toInt())), V3(1, 0, 0));
        for (auto e : obj["elements"].toArray())
            build(e.toObject(), tex, glm::mat3(r));
    }
    if (m.solid || m.pickBoxes.size() > 64)
        m.pickBoxes.clear();
    if (m.faces.empty()) {
        if (specialBlock(*this, id, m)) {
            // The local fallback for signs, beds, chests and banners builds
            // one set of six faces per cuboid. Use those same cuboids to aim.
            for (size_t i = 0; i + 6 <= m.faces.size(); i += 6) {
                BlockBox box{V3(1), V3(0)};
                for (size_t j = i; j < i + 6; ++j)
                    for (auto point : m.faces[j].p) {
                        box.lo = glm::min(box.lo, glm::max(point, V3(0)));
                        box.hi = glm::max(box.hi, glm::min(point, V3(1)));
                    }
                if (glm::all(glm::greaterThan(box.hi, box.lo)))
                    m.pickBoxes.push_back(box);
            }
            return m;
        }
        QString key = "block/" + n;
        if (n == "water" || n == "lava")
            key += "_still";
        if (n.endsWith("_sign"))
            key = "block/oak_planks";
        // Without client assets, keep the visible footprint in agreement
        // with picking. Only a face on the cell boundary can be culled.
        auto placeholder = [&](BlockBox box) {
            box.hi = glm::min(box.hi, V3(1));
            QJsonObject f;
            for (int i = 0; i < 6; ++i) {
                QJsonObject side{{"texture", key}};
                if (i % 2 ? box.lo[i / 2] == 0 : box.hi[i / 2] == 1)
                    side["cullface"] = faces[i];
                f[faces[i]] = side;
            }
            auto units = [](V3 p) { return QJsonArray{16 * p.x, 16 * p.y, 16 * p.z}; };
            build({{"from", units(box.lo)}, {"to", units(box.hi)}, {"faces", f}}, {}, glm::mat3(1));
        };
        const auto &shapes = playerCollision(id);
        if (shapes.empty())
            placeholder({V3(0), V3(1)});
        else
            for (auto box : shapes)
                placeholder(box);
        m.pickBoxes.clear(); // Placeholder geometry. Prefer the built-in shape.
    }
    return m;
}
namespace {
const V3 itemEye = glm::normalize(V3(.85f, .79f, 1));
const V3 itemRight = glm::normalize(glm::cross(V3(0, 1, 0), itemEye));
const V3 itemDown = glm::cross(itemRight, itemEye);
} // namespace

std::vector<Face> Assets::itemFaces(Id id) {
    // At hotbar size a new stem or an isolated strand of wire can be
    // a single pixel. Use its item sprite, leaving world geometry intact.
    const auto name = base(nameOf(id));
    QString sprite;
    if (name == "minecraft:tripwire")
        sprite = "string";
    else if ((name == "minecraft:melon_stem" || name == "minecraft:pumpkin_stem") &&
             stateDefaults(id).value("age") == "0")
        sprite = name == "minecraft:melon_stem" ? "melon_seeds" : "pumpkin_seeds";
    else if (name == "minecraft:barrier" || name == "minecraft:structure_void")
        sprite = name.mid(10);
    else if (name == "minecraft:light")
        sprite = "light_" + stateDefaults(id).value("level").rightJustified(2, '0');
    if (!sprite.isEmpty() && !read(resource("textures", "item/" + sprite) + ".png").isEmpty()) {
        Face face;
        face.texture = texture("item/" + sprite);
        face.normal = itemEye;
        for (int i = 0; i < 4; ++i) {
            face.uv[i] = {i == 1 || i == 2 ? 1 : 0, i >= 2 ? 1 : 0};
            face.p[i] = .5f + itemRight * (face.uv[i].x - .5f) + itemDown * (face.uv[i].y - .5f);
        }
        return {face};
    }
    // A door or bed is one item in the library and in hand, even though
    // its placed geometry is stored in two independent cells.
    auto faces = get(id).faces;
    if (stateCount() >= 65536)
        return faces;
    if (auto pair = partner(id); pair.other) {
        for (auto f : get(pair.other).faces) {
            for (auto &point : f.p)
                point += V3(pair.offset);
            faces.push_back(f);
        }
        V3 lo(3), hi(-3);
        for (auto &f : faces)
            for (auto p : f.p) {
                lo = glm::min(lo, p);
                hi = glm::max(hi, p);
            }
        for (auto &f : faces)
            for (auto &point : f.p)
                point = (point - (lo + hi) * .5f) * .60f + .5f;
    }
    return faces;
}

QPixmap Assets::icon(Id id) {
    if (icons.contains(id))
        return icons.value(id);
    QPixmap pix(96, 96);
    pix.fill(Qt::transparent);
    QPainter painter(&pix);
    auto faces = itemFaces(id);
    bool bright = get(id).bright;
    auto project = [&](V3 p) { return V2(glm::dot(p, itemRight), glm::dot(p, itemDown)); };
    V2 lo(1000), hi(-1000);
    std::multimap<float, const Face *> order;
    for (auto &f : faces) {
        if (glm::dot(f.normal, itemEye) <= 0)
            continue;
        order.emplace(glm::dot((f.p[0] + f.p[2]) * .5f, itemEye), &f);
        for (auto vertex : f.p) {
            lo = glm::min(lo, project(vertex));
            hi = glm::max(hi, project(vertex));
        }
    }
    // Fit tall banners and the corners of full cubes. Center and enlarge
    // small items without making a button look as large as a wall panel.
    const float span = std::max({.001f, hi.x - lo.x, hi.y - lo.y});
    const float scale = std::min({92.f / span, std::max(54.f, 68.f / span), 112.f});
    const V2 center = .5f * (lo + hi);
    for (auto [depth, face] : order) {
        auto &f = *face;
        QPolygonF src, dst;
        for (int j = 0; j < 4; j++) {
            src << QPointF(f.uv[j].x * tileSize, f.uv[j].y * tileSize);
            auto xy = (project(f.p[j]) - center) * scale + 48.f;
            dst << QPointF(xy.x, xy.y);
        }
        QTransform xf;
        if (!QTransform::quadToQuad(src, dst, xf))
            continue;
        auto image = textures[f.texture];
        float shade = bright ? 1.f : f.normal.y > .7 ? 1.06f : f.normal.x > .7 ? .68f : .88f;
        for (int y = 0; y < tileSize; y++) {
            auto row = image.scanLine(y);
            for (int x = 0; x < tileSize; x++)
                for (int k = 0; k < 3; k++)
                    row[4 * x + k] = std::min(255, int(row[4 * x + k] * shade));
        }
        painter.setTransform(xf);
        auto rect = src.boundingRect();
        painter.drawImage(rect, image, rect);
    }
    painter.end();
    icons.insert(id, pix);
    return pix;
}
