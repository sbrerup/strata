#include "play.h"
#include "view.h"
#include <glm/gtc/matrix_transform.hpp>

float PlayMode::previewStrength() const {
    // Let the new surface read for a moment. Turning to place elsewhere
    // should restore a full-strength preview without waiting for the swing.
    const float strength = restingHit ? .36f : 1.f;
    if (!swing)
        return strength;
    float turn = glm::smoothstep(.0001f, .002f, 1.f - glm::dot(actionDirection, view->forward));
    return std::max(turn, glm::mix(.1f, strength, glm::smoothstep(.08f, .94f, 1.f - swing)));
}

void PlayMode::confirmAction(bool remove) {
    denied = 0;
    placed.clear();
    if (paused || view->reduceMotion) {
        swing = 0;
        chips.clear();
        return;
    }
    swing = 1;
    actionDirection = view->forward;
    if (!remove) {
        if (!usingBlock)
            for (auto [p, id] : preview)
                if (auto actual = view->w.get(p))
                    placed[p] = actual;
        return;
    }

    // A few small chips leave the struck surface. Use the face's own
    // texture and keep both the count and lifetime independent of frame rate.
    const auto &model = view->assets.get(target.id);
    if (model.faces.empty() || playerCollision(target.id).empty())
        return;
    const V3 n(target.normal);
    const auto &face =
        *std::ranges::max_element(model.faces, {}, [&](const Face &f) { return glm::dot(n, f.normal); });
    const V3 u = n.y ? V3(1, 0, 0) : V3(0, 1, 0), v = glm::cross(n, u);
    unsigned seed = ++sequence * 0x9e3779b9u;
    auto random = [&] {
        seed = 1664525u * seed + 1013904223u;
        return float(seed >> 8) / 16777216.f;
    };
    if (chips.size() > 14)
        chips.erase(chips.begin(), chips.end() - 14);
    for (int i = 0; i < 7; ++i) {
        float angle = (i + random() * .65f) * (6.2831853f / 7);
        V3 outward = u * std::cos(angle) + v * std::sin(angle);
        V3 start = glm::clamp(target.point + outward * (.07f + .16f * random()), target.surface.lo,
                              target.surface.hi);
        auto velocity = outward * (.65f + 1.35f * random()) + n * (.35f + .75f * random());
        velocity.y += .8f;
        chips.push_back({start, velocity, glm::normalize(outward + .5f * n),
                         V2(.12f + .76f * random(), .12f + .76f * random()), face.texture,
                         .035f + .054f * random(), 7.f + 14.f * random(), 0, .19f + .11f * random()});
    }
}

void PlayMode::advanceChips(float seconds) {
    std::erase_if(chips, [&](Chip &chip) {
        chip.age += seconds;
        if (chip.age >= chip.lifetime)
            return true;
        chip.velocity.y -= 9.f * seconds;
        chip.position += seconds * chip.velocity;
        chip.velocity.y -= 9.f * seconds;
        if (player.floorY && chip.position.y < *player.floorY)
            return true;
        auto cell = Pos(glm::floor(chip.position));
        auto local = chip.position - V3(cell);
        for (auto box : playerCollision(visible(cell)))
            if (glm::all(glm::greaterThanEqual(local, box.lo)) && glm::all(glm::lessThan(local, box.hi)))
                return true;
        return false;
    });
}

void View::drawChips() {
    // Stream small textured cuboids into the same depth-tested world pass
    // as the blocks. No new GPU resources, shadows or exported geometry.
    std::vector<Vertex> vertices;
    vertices.reserve(play->chips.size() * 36);
    for (auto &chip : play->chips) {
        float fade = 1.f - glm::smoothstep(.53f, 1.f, chip.age / chip.lifetime);
        float size = chip.size * fade * std::clamp(glm::dot(chip.position - eye, forward), 0.f, 1.f);
        auto turn = glm::mat3(glm::rotate(Mat(1), chip.age * chip.spin, chip.axis));
        for (int i = 0; i < 6; ++i) {
            V3 normal = turn * V3(dirs[i]);
            if (glm::dot(eye - chip.position, normal) <= 0)
                continue;
            auto a = turn[(i / 2 + 1) % 3], b = turn[(i / 2 + 2) % 3];
            float light = .72f + .26f * normal.y - .1f * normal.x;
            for (int j : {0, 1, 2, 2, 3, 0}) {
                V2 corner(j == 1 || j == 2 ? 1 : -1, j >= 2 ? 1 : -1);
                V3 point = chip.position + size * .5f * (normal + corner.x * a + corner.y * b);
                vertices.push_back({point, V3(chip.uv + .09f * corner, chip.texture), V2(light, .7f)});
            }
        }
    }
    if (vertices.empty())
        return;
    storeMesh(ghost, vertices, vertices.size());
    shader.bind();
    glBindVertexArray(ghost.vao);
    glDrawArrays(GL_TRIANGLES, 0, vertices.size());
    shader.release();
}
