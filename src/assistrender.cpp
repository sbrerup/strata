#include "assist.h"
#include "blocklight.h"
#include "furnishings.h"
#include "site.h"

namespace assist {
namespace {
// Offscreen Qt has no guaranteed OpenGL context. Project the editor's placed
// faces directly, retaining sub-block offsets and depth across cell boundaries.
struct Camera {
    V3 eye, right, down, center;
    float scale;
    V3 middle;
    Camera(Pos span, QJsonValue view, QSize size) {
        if (view.isString()) {
            int side = elevations.indexOf(view.toString());
            if (side < 0)
                fail("Choose an elevation from " + elevations.join(", ") + ".");
            eye = dirs[side];
            right = eye.y ? V3(1, 0, 0) : glm::cross(V3(0, 1, 0), eye);
        } else {
            auto turns = view.toInt(-1);
            if (turns < 0 || turns > 3)
                fail("Choose a rotation from 0 to 3 quarter-turns.");
            eye = glm::normalize(V3(.85, .79, 1));
            for (int i = 0; i < turns; ++i)
                eye = {eye.z, eye.y, -eye.x};
            right = glm::normalize(glm::cross(V3(0, 1, 0), eye));
        }
        down = glm::cross(right, eye);
        center = V3(span) * .5f;
        scale = .93f * std::min(size.width() / glm::dot(V3(span), glm::abs(right)),
                                size.height() / glm::dot(V3(span), glm::abs(down)));
        middle = {size.width() * .5f, size.height() * .5f, 0};
    }
    V3 project(V3 p) const {
        auto d = p - center;
        return middle + V3(scale * glm::dot(d, right), scale * glm::dot(d, down), glm::dot(d, eye));
    }
};

struct Raster {
    Camera camera;
    QImage image;
    std::vector<float> depth;
    QList<RenderPick> *picks;
    Raster(Pos span, QJsonValue view, QSize size, QList<RenderPick> *probes)
        : camera(span, view, size), image(probes ? QSize() : size, QImage::Format_RGB32),
          depth(probes ? probes->size() : size.width() * size.height(),
                -std::numeric_limits<float>::infinity()),
          picks(probes) {
        if (!picks)
            image.fill(QColor("#272e38"));
    }

    // Orthographic projection keeps model quads as parallelograms. Invert
    // their two edges once for texture, depth and corner light interpolation.
    void draw(const Face &face, V3 p, glm::vec4 light, const QImage &texture, bool blend, const Pos *owner) {
        auto a = camera.project(p + face.p[0]);
        auto dx = camera.project(p + face.p[1]) - a;
        auto dy = camera.project(p + face.p[3]) - a;
        float det = dx.x * dy.y - dy.x * dx.y;
        if (!std::isfinite(det) || std::abs(det) < 1e-6f)
            return;
        auto lo = a + glm::min(dx, V3(0)) + glm::min(dy, V3(0));
        auto hi = a + glm::max(dx, V3(0)) + glm::max(dy, V3(0));
        V2 along(dy.y / det, -dy.x / det), across(-dx.y / det, dx.x / det);
        auto u = face.uv[1] - face.uv[0], v = face.uv[3] - face.uv[0];
        auto fragment = [&](V2 xy, float nearDepth, auto write) {
            const auto r = xy - V2(a);
            auto s = glm::dot(along, r), t = glm::dot(across, r);
            if (std::min(s, t) < -.00001f || std::max(s, t) > 1.00001f)
                return;
            float d = a.z + dx.z * s + dy.z * t;
            if (d < nearDepth)
                return;
            auto uv = glm::clamp(face.uv[0] + u * s + v * t, V2(0), V2(.999999f));
            auto c = texture.constScanLine(int(uv.y * texture.height())) + 4 * int(uv.x * texture.width());
            if (c[3] >= 21)
                write(d, s, t, c);
        };
        if (picks) {
            for (int i = 0; i < picks->size(); ++i) {
                auto &pick = (*picks)[i];
                // The ordinary image is supersampled at twice the output size.
                V2 xy(2 * pick.pixel.x() + 1, 2 * pick.pixel.y() + 1);
                if (xy.x < lo.x || xy.y < lo.y || xy.x > hi.x || xy.y > hi.y)
                    continue;
                fragment(xy, depth[i], [&](float d, float, float, const uchar *) {
                    depth[i] = d;
                    pick.cell = owner ? std::optional<Pos>(*owner) : std::nullopt;
                    pick.detail = !owner;
                    pick.normal = face.normal;
                });
            }
            return;
        }
        int x0 = int(std::clamp(lo.x, 0.f, float(image.width())));
        int x1 = int(std::clamp(hi.x + 1, 0.f, float(image.width())));
        int y0 = int(std::clamp(lo.y, 0.f, float(image.height())));
        int y1 = int(std::clamp(hi.y + 1, 0.f, float(image.height())));
        for (int y = y0; y < y1; ++y) {
            auto row = reinterpret_cast<QRgb *>(image.scanLine(y));
            auto z = depth.data() + y * image.width();
            for (int x = x0; x < x1; ++x) {
                fragment({x + .5f, y + .5f}, z[x], [&](float d, float s, float t, const uchar *c) {
                    float shade =
                        glm::mix(glm::mix(light[0], light[1], s), glm::mix(light[3], light[2], s), t);
                    auto rgb = V3(c[0], c[1], c[2]) * shade * V3(1.09, 1.065, 1.02);
                    rgb = glm::mix(V3(glm::dot(rgb, V3(.22, .7, .08))), rgb, 1.12f);
                    if (blend) {
                        auto back = row[x];
                        rgb = glm::mix(V3(qRed(back), qGreen(back), qBlue(back)), rgb, c[3] / 255.f);
                    } else
                        z[x] = d;
                    auto result = glm::clamp(rgb, V3(0), V3(255));
                    row[x] = qRgb(int(result.r), int(result.g), int(result.b));
                });
            }
        }
    }
};
} // namespace

QImage render(Assets &assets, const World &w, Box area, QJsonValue view, QSize size, QStringList *warnings,
              QList<RenderPick> *picks) {
    if (!area.valid())
        fail("Select a non-empty region to render.");
    auto site = siteContext(w);
    auto scene = buildFurnishings(w, assets, site.get(), area);
    Raster raster(area.size(), view, size * 2, picks);
    struct Layer {
        const Face *face;
        V3 position;
        glm::vec4 shades;
        float depth;
    };
    std::vector<Layer> glass;
    auto visible = [&](const Face &face) { return glm::dot(face.normal, raster.camera.eye) > 0; };
    auto paint = [&](const Face &f, V3 pos, glm::vec4 shades, bool blend, const Pos *owner = nullptr) {
        const auto &texture = f.texture < 0 ? scene.decals.at(-1 - f.texture) : assets.textures.at(f.texture);
        raster.draw(f, pos, shades, texture, blend, owner);
    };
    auto surface = [&](const Face &f, V3 pos, glm::vec4 shades, bool blend, const Pos *owner = nullptr) {
        if (!blend || picks)
            return paint(f, pos, shades, false, owner);
        if (glass.size() >= 1500000)
            fail("Render a smaller area with fewer transparent faces.");
        auto center = pos + (f.p[0] + f.p[2]) * .5f;
        glass.push_back({&f, pos, shades, glm::dot(center, raster.camera.eye)});
    };
    int occupied = 0;
    QSet<Id> states;
    auto read = [&](Pos p) -> Id { return area.has(p) ? siteBlock(w, site.get(), p) : 0; };
    auto add = [&](Pos p, Id id, bool terrain) {
        if (++occupied > 500000)
            fail("Render a smaller region (up to 500,000 occupied cells).");
        states.insert(id);
        if (states.size() > 1024)
            fail("Render a region with fewer distinct block states.");
        const auto &model = assets.get(id);
        lighting::faces(
            assets, p, id, model, terrain, read, visible,
            [&](const Face &f, glm::vec4 shades) { surface(f, V3(p - area.lo), shades, model.glass, &p); },
            !picks);
    };
    w.visit(area, [&](Pos p, Id id) { add(p, id, false); });
    if (site)
        site->terrain.visit(area, [&](Pos p, Id id) {
            if (!w.get(p) && !w.intent.clears(p))
                add(p, id, true);
        });
    for (const auto &[face, bright, blend] : scene.surfaces)
        if (visible(face))
            surface(face, -V3(area.lo), glm::vec4(lighting::detail(face, bright)), blend);
    std::sort(glass.begin(), glass.end(), [](const Layer &a, const Layer &b) { return a.depth < b.depth; });
    for (const auto &g : glass)
        paint(*g.face, g.position, g.shades, true);
    if (warnings) {
        *warnings += scene.warnings;
        if (!assets.jar)
            *warnings << "No client assets found. Using built-in shapes and placeholder textures.";
        if (assets.full)
            *warnings << "Some textures exceed the editor atlas limit.";
        warnings->removeDuplicates();
    }
    return picks ? QImage{} : raster.image.scaled(size, Qt::IgnoreAspectRatio, Qt::SmoothTransformation);
}

QImage render(const World &w, Box area, int turns) {
    Assets assets;
    return render(assets, w, area, turns, {840, 640});
}

QImage exportPreview(const World &w, Box area, QStringList &warnings) {
    if (!w.count && w.entities.list.empty())
        return {};
    if (w.count > 500000) {
        warnings << "No thumbnail for designs over 500,000 blocks.";
        return {};
    }
    // A flat export contains just the design. Keep the editor's background
    // survey, even if it is visible in the viewport, out of the thumbnail.
    World design;
    design.chunks = w.chunks;
    design.count = w.count;
    design.entities = w.entities;
    try {
        Assets assets;
        return render(assets, design, area, 2, {512, 512}, &warnings);
    } catch (const std::runtime_error &error) {
        warnings << "No export thumbnail. " + QString::fromUtf8(error.what());
        return {};
    }
}
} // namespace assist
