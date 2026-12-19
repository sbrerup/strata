#include "terrain.h"
#include "editor.h"
#include "site.h"
#include "modeling.h"
#include "placement.h"

namespace {
enum ToolMode { Raise, Carve, Smooth, Flatten, Terrace, River, Coast, Layers, Plant };
struct Settings {
    int mode = Raise, biome = 0, amplitude = 4, target = 0, soil = 2, seed = 1, density = 0, radius = 80;
    int x = 0, z = 0;
    bool east = false;
};
struct TerrainEdit {
    QImage map;
    Map<generated::Cell> writes;
    int fill = 0, cut = 0, changed = 0, skipped = 0, plants = 0, banks = 0;
    Pos first{};
};
bool earth(Id id) {
    static const QStringList terrain = {
        "dirt",      "coarse_dirt", "rooted_dirt",   "podzol",     "grass_block", "mycelium",
        "mud",       "clay",        "gravel",        "stone",      "deepslate",   "sand",
        "sandstone", "red_sand",    "red_sandstone", "granite",    "diorite",     "andesite",
        "calcite",   "tuff",        "terracotta",    "snow_block", "moss_block",  "muddy_mangrove_roots",
        "packed_mud"};
    static QHash<Id, bool> cached;
    if (!cached.contains(id)) {
        auto n = base(nameOf(id));
        cached[id] = n.startsWith("minecraft:") && (terrain.contains(n.mid(10)) || n.endsWith("_terracotta"));
    }
    return cached[id];
}
TerrainEdit terrainPlan(const World &w, const Survey *site, Box area, Settings s) {
    auto size = area.size();
    if (size.x > 1024 || size.z > 1024 || area.volume() > 4000000)
        fail("Choose a region up to 1,024 blocks per side and four million cells.");
    TerrainEdit plan;
    plan.map = QImage(size.x, size.z, QImage::Format_RGB32);
    const int count = size.x * size.z;
    QList<int> height(count, area.lo.y - 1), finish(count, area.lo.y - 1);
    QBitArray blocked(count);
    auto index = [&](int x, int z) { return (z - area.lo.z) * size.x + x - area.lo.x; };
    auto water = block("water");
    auto read = [&](Pos p) { return siteBlock(w, site, p); };
    auto locked = [&](Pos p) { return isProtected(site, p) || w.tile(p) || (site && site->terrain.tile(p)); };
    auto liquid = [](Id id) { return id && base(nameOf(id)) == "minecraft:water"; };
    auto each = [&](auto fn) {
        for (int z = area.lo.z; z <= area.hi.z; ++z)
            for (int x = area.lo.x; x <= area.hi.x; ++x)
                fn(x, z, index(x, z));
    };
    // Conservatively skip complete columns occupied by structures. Height
    // sampling uses the unchanged selection so smoothing has no traversal bias.
    each([&](int x, int z, int i) {
        for (int y = area.hi.y; y >= area.lo.y; --y) {
            Pos p(x, y, z);
            auto id = read(p);
            if (locked(p) || (id && !earth(id) && !liquid(id))) {
                blocked.setBit(i);
                ++plan.skipped;
                break;
            }
            if (id && !liquid(id) && height[i] < area.lo.y)
                height[i] = y;
        }
    });
    const auto top = block(s.biome == 1 ? "sand" : s.biome == 2 ? "podzol" : "grass_block");
    const auto sub = block(s.biome == 1 ? "sandstone" : "dirt");
    const auto rock = block(s.biome == 1 ? "terracotta" : s.biome == 2 ? "andesite" : "stone");
    auto propose = [&](Pos p, Id id) {
        auto old = read(p);
        if (old == id) {
            plan.writes.erase(p);
            return;
        }
        plan.writes[p] = {id, w.intent.clears(p) || (!id && site && site->terrain.get(p))};
    };
    auto resulting = [&](Pos p) {
        auto found = plan.writes.find(p);
        if (found != plan.writes.end())
            return found->second.block;
        return read(p);
    };
    QBitArray waterColumns(count);
    each([&](int x, int z, int i) {
        auto pixel = [&](QRgb rgb) { plan.map.setPixel(x - area.lo.x, z - area.lo.z, rgb); };
        if (blocked.testBit(i)) {
            pixel(0xff945553);
            return;
        }
        int old = height[i], h = old;
        double dx = (x - s.x) / std::max(1., size.x * s.radius * .005);
        double dz = (z - s.z) / std::max(1., size.z * s.radius * .005);
        auto falloff = std::max(0., 1. - (dx * dx + dz * dz));
        bool wet = false;
        if (s.mode == Raise || s.mode == Carve)
            h += qRound(s.amplitude * falloff * falloff) * (s.mode == Raise ? 1 : -1);
        else if (s.mode == Smooth) {
            int sum = 0, n = 0;
            const int r = std::min(s.amplitude, 5);
            for (int a = std::max(area.lo.x, x - r); a <= std::min(area.hi.x, x + r); ++a)
                for (int b = std::max(area.lo.z, z - r); b <= std::min(area.hi.z, z + r); ++b) {
                    int j = index(a, b);
                    if (!blocked.testBit(j)) {
                        sum += height[j] - area.lo.y;
                        ++n;
                    }
                }
            h = area.lo.y + qRound(double(sum) / n);
        } else if (s.mode == Flatten)
            h = s.target;
        else if (s.mode == Terrace && old >= area.lo.y)
            h = s.target + int(std::floor(double(old - s.target) / s.amplitude)) * s.amplitude;
        else if (s.mode == River || s.mode == Coast) {
            double across = s.east ? dz : dx;
            double along = s.east ? double(x - area.lo.x) / size.x : double(z - area.lo.z) / size.z;
            double meander = .28 * std::sin(6.283185 * along + .07 * s.seed);
            if (s.mode == River)
                across = std::abs(across - meander) * 3. - 1.;
            else
                across += meander;
            wet = across < 0;
            h = wet ? s.target - std::max(1, qRound(s.amplitude * std::min(1., -across)))
                    : std::max(s.target, old);
        }
        h = std::clamp(h, area.lo.y - 1, area.hi.y);
        finish[i] = h;
        if (s.mode != Plant &&
            (h != old || s.mode == Layers || s.mode == Flatten || s.mode == River || s.mode == Coast)) {
            for (int y = area.lo.y; y <= area.hi.y; ++y) {
                Pos p(x, y, z);
                if (y > h) {
                    if (wet && y <= s.target) {
                        propose(p, water);
                        waterColumns.setBit(i);
                    } else if (y <= old || liquid(read(p)))
                        propose(p, 0);
                } else if (y > old || h - y <= s.soil || s.mode == Layers || s.mode == Flatten || !read(p)) {
                    Id id = y == h ? (wet ? block("gravel") : top) : h - y <= s.soil ? sub : rock;
                    // Keep gravity blocks supported even at the bottom of a shallow slice.
                    if (y == area.lo.y && (id == block("sand") || id == block("gravel")) &&
                        (!read(p + dirs[3]) || liquid(read(p + dirs[3]))))
                        id = sub;
                    propose(p, id);
                }
            }
        }
        const int tint = 30 + int(70. * (h - area.lo.y + 1) / size.y);
        pixel(wet             ? 0xff427fa5
              : h < area.lo.y ? 0xff212c39
              : s.biome == 1  ? qRgb(tint + 120, tint + 90, tint + 30)
                              : qRgb(tint + 14, tint + 80, tint + 42));
    });
    // Sample a deterministic grid so changing the seed only moves vegetation.
    if (s.density) {
        for (int z = area.lo.z + 2; z <= area.hi.z - 2; z += 6)
            for (int x = area.lo.x + 2; x <= area.hi.x - 2; x += 6) {
                quint32 hash = quint32(PosHash{}({x, s.seed, z}));
                hash ^= hash >> 16;
                hash *= 0x7feb352du;
                hash ^= hash >> 15;
                if (int(hash % 100) >= s.density)
                    continue;
                int i = index(x, z), h = finish[i];
                if (blocked.testBit(i) || h < area.lo.y || h + (s.biome == 1 ? 3 : 5) > area.hi.y)
                    continue;
                Pos ground(x, h, z);
                auto baseId = resulting(ground);
                bool desert = s.biome == 1;
                if (desert ? baseId != block("sand")
                           : (baseId != block("dirt") && baseId != block("grass_block") &&
                              baseId != block("podzol")))
                    continue;
                Map<Id> plant;
                auto trunk = block(desert ? "cactus" : s.biome == 2 ? "spruce_log" : "oak_log");
                for (int y = 1; y <= (desert ? 3 : 4); ++y)
                    plant[ground + y * dirs[2]] = trunk;
                if (!desert) {
                    auto leaf = placementDefault(block(s.biome == 2 ? "spruce_leaves" : "oak_leaves"));
                    for (int a = -2; a <= 2; ++a)
                        for (int b = -2; b <= 2; ++b)
                            for (int y = 2; y <= 5; ++y)
                                if (std::abs(a) + std::abs(b) <= std::min(3, 5 - y + (s.biome == 0)) &&
                                    (a || b || y == 5))
                                    plant[ground + Pos(a, y, b)] = leaf;
                }
                bool fits = true;
                for (const auto &[p, id] : plant) {
                    if (resulting(p) || blocked.testBit(index(p.x, p.z)))
                        fits = false;
                    if (desert)
                        for (int side : {0, 1, 4, 5})
                            if (resulting(p + dirs[side]))
                                fits = false;
                }
                if (!fits)
                    continue;
                for (const auto &[p, id] : plant) {
                    propose(p, id);
                    plan.map.setPixel(p.x - area.lo.x, p.z - area.lo.z, 0xff264f39);
                }
                ++plan.plants;
            }
    }
    each([&](int x, int z, int i) {
        if (!waterColumns.testBit(i))
            return;
        for (int y = finish[i] + 1; y <= s.target; ++y)
            for (int side : {0, 1, 4, 5, 3}) {
                auto id = resulting(Pos(x, y, z) + dirs[side]);
                if (liquid(id) || supportsFace(id, -dirs[side]))
                    continue;
                ++plan.banks;
                plan.map.setPixel(x - area.lo.x, z - area.lo.z, 0xffefb466);
                return;
            }
    });
    // Planting can replace a pending cut. Count the final operation once.
    for (const auto &[p, cell] : plan.writes) {
        auto old = read(p);
        if (!old)
            ++plan.fill;
        else if (!cell.block)
            ++plan.cut;
        else
            ++plan.changed;
        if (old && plan.cut + plan.changed == 1)
            plan.first = p;
    }
    return plan;
}

struct TerrainMap : QWidget {
    const TerrainEdit &plan;
    std::function<void(QPoint)> choose;
    TerrainMap(const TerrainEdit &plan) : plan(plan) { setObjectName("terrainMap"); }
    QRect frame() const {
        auto fit = plan.map.size().scaled(size(), Qt::KeepAspectRatio).expandedTo({1, 1});
        return QRect(QPoint((width() - fit.width()) / 2, (height() - fit.height()) / 2), fit);
    }
    void paintEvent(QPaintEvent *) override {
        if (plan.map.isNull())
            return;
        QPainter p(this);
        p.drawImage(frame(), plan.map);
    }
    void mousePressEvent(QMouseEvent *e) override {
        if (plan.map.isNull() || !frame().contains(e->pos()))
            return;
        auto q = e->pos() - frame().topLeft();
        choose({q.x() * plan.map.width() / frame().width(), q.y() * plan.map.height() / frame().height()});
    }
};
} // namespace

void showTerrainTools(Editor &e) {
    if (!e.w.selection) {
        e.notify("Select a terrain volume first, including space for hills or trees.");
        return;
    }
    const auto area = *e.w.selection;
    const auto site = siteContext(e.w);
    TerrainEdit plan;
    QDialog d(&e);
    d.setObjectName("terrainDialog");
    d.setWindowTitle("Shape terrain");
    d.resize(790, 600);
    auto layout = new QVBoxLayout(&d);
    layout->setContentsMargins(18, 16, 18, 16);
    layout->setSpacing(10);
    auto intro =
        new QLabel(dims(area.size()) + "  ·  " + coords(area.lo, ", ") + "  to  " + coords(area.hi, ", ") +
                   "\nStone, earth and similar materials count as terrain, including built walls. "
                   "Columns with other materials, protected cells or block data stay intact.");
    intro->setWordWrap(true);
    layout->addWidget(intro);
    auto body = new QHBoxLayout;
    layout->addLayout(body, 1);
    auto form = new QFormLayout;
    body->addLayout(form, 2);
    auto list = [&](QString key, QString label, QStringList choices) {
        auto combo = new QComboBox;
        combo->setObjectName("terrain" + key);
        combo->addItems(choices);
        form->addRow(label, combo);
        return combo;
    };
    auto spin = [&](QString key, QString title, int low, int high, int level) {
        auto n = new QSpinBox;
        n->setObjectName("terrain" + key);
        n->setRange(low, high);
        n->setValue(level);
        n->setKeyboardTracking(false);
        form->addRow(title, n);
        return n;
    };
    auto mode = list("Mode", "Operation",
                     {"Sculpt hill", "Carve valley", "Smooth heights", "Flatten", "Terrace", "River",
                      "Coastline", "Geological layers", "Plant only"});
    auto biome = list("Biome", "Biome", {"Grassland", "Desert", "Taiga"});
    auto target = spin("Level", "Level Y", area.lo.y, area.hi.y, e.v->planeOrigin.y);
    auto amplitude = spin("Amount", "Height / depth", 1, 128, 4);
    auto cx = spin("X", "Center X", area.lo.x, area.hi.x, (area.lo.x + area.hi.x) / 2);
    auto cz = spin("Z", "Center Z", area.lo.z, area.hi.z, (area.lo.z + area.hi.z) / 2);
    auto radius = spin("Radius", "Width %", 5, 200, 80);
    auto direction = list("Axis", "Water axis", {"North to south", "West to east"});
    auto soil = spin("Soil", "Subsoil depth", 0, 32, 2);
    auto density = spin("Density", "Planting %", 0, 100, 0);
    auto seed = spin("Seed", "Seed", 1, 99999, 1);
    auto description = new QLabel;
    description->setWordWrap(true);
    description->setObjectName("tiny");
    form->addRow(description);
    auto map = new TerrainMap(plan);
    map->setMinimumSize(320, 270);
    map->setSizePolicy(QSizePolicy::Ignored, QSizePolicy::Ignored);
    body->addWidget(map, 3);
    auto legend = new QLabel(
        "Top view  ·  Brighter land is higher. Red columns stay intact. Amber marks open water edges.");
    legend->setObjectName("tiny");
    layout->addWidget(legend);
    auto summary = new QLabel;
    summary->setObjectName("terrainSummary");
    summary->setWordWrap(true);
    summary->setMinimumHeight(40);
    layout->addWidget(summary);
    auto actions = new QHBoxLayout;
    layout->addLayout(actions);
    auto replace = new QCheckBox("Allow replacements and excavation");
    replace->setObjectName("terrainReplace");
    actions->addWidget(replace);
    actions->addStretch();
    auto button = [&](QString name, QString text) {
        auto b = new QPushButton(text);
        b->setObjectName("terrain" + name);
        b->setAutoDefault(false);
        actions->addWidget(b);
        return b;
    };
    auto cancel = button("Cancel", "Cancel"), review = button("Preview", "Preview changes"),
         apply = button("Apply", "Apply terrain");
    bool ready = false;
    auto enable = [&] {
        apply->setEnabled(ready && !plan.writes.empty() &&
                          (!(plan.cut || plan.changed || plan.banks) || replace->isChecked()));
    };
    auto invalidate = [&] {
        ready = false;
        replace->setChecked(false);
        replace->hide();
        enable();
        int tool = mode->currentIndex();
        bool sculpt = tool == Raise || tool == Carve, water = tool == River || tool == Coast;
        form->setRowVisible(target, tool == Flatten || tool == Terrace || water);
        form->setRowVisible(amplitude, sculpt || water || tool == Smooth || tool == Terrace);
        form->setRowVisible(cx, sculpt || (water && direction->currentIndex() == 0));
        form->setRowVisible(cz, sculpt || (water && direction->currentIndex() == 1));
        form->setRowVisible(radius, sculpt || water);
        form->setRowVisible(direction, water);
        form->setRowVisible(soil, tool != Plant);
        form->setRowVisible(seed, water || density->value() > 0);
        map->setCursor(sculpt || water ? Qt::CrossCursor : Qt::ArrowCursor);
        QStringList details = {"Grass, dirt and stone. Oak groves.",
                               "Sand, sandstone and terracotta. Cacti on sand.",
                               "Podzol, dirt and andesite. Spruce on soil."};
        description->setText(details[biome->currentIndex()] +
                             (tool == Smooth    ? " Smoothing radius uses Height up to 5."
                              : tool == Terrace ? " Terraces follow Level Y and the selected height."
                              : water  ? " Click to set the bank or river center. Verify flow in game."
                              : sculpt ? " Click the map to move the center."
                                       : " Planting samples a six-block grid."));
        summary->setText("Preview again to inspect the new terrain.");
    };
    auto preview = [&] {
        invalidate();
        try {
            Settings s{mode->currentIndex(),
                       biome->currentIndex(),
                       amplitude->value(),
                       target->value(),
                       soil->value(),
                       seed->value(),
                       density->value(),
                       radius->value(),
                       cx->value(),
                       cz->value(),
                       direction->currentIndex() != 0};
            plan = terrainPlan(e.w, site.get(), area, s);
            map->update();
            QString text =
                QString("%1 added  ·  %2 excavated  ·  %3 replaced  ·  Plants %4  ·  Skipped columns %5")
                    .arg(plan.fill)
                    .arg(plan.cut)
                    .arg(plan.changed)
                    .arg(plan.plants)
                    .arg(plan.skipped);
            if (plan.cut || plan.changed)
                text += "\nFirst affected block at " + coords(plan.first, ", ") + ". ";
            if (plan.banks)
                text += QString("%1 open water edges may spill.").arg(plan.banks);
            if (plan.writes.empty())
                text += " No changes in this selection.";
            summary->setText(text);
            replace->setVisible(plan.cut || plan.changed || plan.banks);
            replace->setText(plan.banks ? "Accept affected blocks and open water"
                                        : "Allow replacements and excavation");
            ready = true;
            enable();
        } catch (const std::exception &ex) {
            summary->setText(ex.what());
        }
    };
    map->choose = [&](QPoint p) {
        int op = mode->currentIndex();
        if (op != River && op != Coast && op != Raise && op != Carve)
            return;
        cx->setValue(area.lo.x + p.x());
        cz->setValue(area.lo.z + p.y());
        preview();
    };
    for (auto n : d.findChildren<QSpinBox *>())
        QObject::connect(n, &QSpinBox::valueChanged, &d, invalidate);
    for (auto c : d.findChildren<QComboBox *>())
        QObject::connect(c, &QComboBox::currentIndexChanged, &d, invalidate);
    QObject::connect(mode, &QComboBox::currentIndexChanged, &d, [&](int i) {
        if (i == Plant && density->value() == 0)
            density->setValue(50);
    });
    QObject::connect(review, &QPushButton::clicked, &d, preview);
    QObject::connect(replace, &QCheckBox::toggled, &d, enable);
    QObject::connect(cancel, &QPushButton::clicked, &d, &QDialog::reject);
    QObject::connect(apply, &QPushButton::clicked, &d, &QDialog::accept);
    preview();
    if (d.exec() && apply->isEnabled() && ready)
        e.apply("Shape terrain", [&] { generated::write(e.w, plan.writes); });
}
