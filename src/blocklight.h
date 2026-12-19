#pragma once
#include "blocks.h"

// Both the interactive mesh and the headless renderer use the same placed
// model, neighbor culling and corner occlusion, including at a cut plane.
namespace lighting {
inline const V3 sun = glm::normalize(V3(-.55, 1, .48));
inline float detail(const Face &face, bool bright) {
    return bright ? 1.f : .76f + .28f * std::max(0.f, glm::dot(face.normal, sun));
}

template <class Read, class Visible, class Emit>
void faces(Assets &assets, Pos p, Id id, const Model &m, bool terrain, Read read, Visible visible,
           Emit emitFace, bool shade = true) {
    auto solid = [&](Pos pos) {
        auto other = read(pos);
        return other && assets.get(other).solid;
    };
    for (const auto &f : m.faces) {
        if (!visible(f))
            continue;
        if (f.cull >= 0) {
            auto n = read(p + dirs[f.cull]);
            if (n && (assets.get(n).solid || (n == id && m.glass)))
                continue;
        }
        if (!shade) {
            emitFace(f, glm::vec4(1.f));
            continue;
        }
        float brightness = m.bright ? 1.32f
                                    : .691f + .307f * std::max(0.f, glm::dot(f.normal, sun)) +
                                          .09f * f.normal.y + .065f * std::max(f.normal.z, 0.f);
        glm::vec4 shades(brightness * (terrain ? .65f : 1.f));
        if (f.cull >= 0 && !m.bright) {
            int a = (f.cull / 2 + 1) % 3, b = (a + 1) % 3;
            Pos o = p + dirs[f.cull], dx{}, dy{};
            for (int j = 0; j < 4; ++j) {
                dx[a] = f.p[j][a] > .5f ? 1 : -1;
                dy[b] = f.p[j][b] > .5f ? 1 : -1;
                int count = solid(o + dx) + solid(o + dy);
                count += count == 2 || solid(o + dx + dy);
                shades[j] *= 1.f - .102f * count;
            }
        }
        emitFace(f, shades);
    }
}
} // namespace lighting
