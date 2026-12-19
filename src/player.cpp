#include "player.h"

namespace {
constexpr float radius = .3f, stepHeight = .6f, epsilon = .00001f;
constexpr BlockBox cube{{0, 0, 0}, {1, 1, 1}};

V3 facing(const Props &props) {
    auto dir = props.value("facing");
    return dir == "east" ? dirs[0] : dir == "west" ? dirs[1] : dir == "south" ? dirs[4] : dirs[5];
}

// Keep a slice of the box against one face.
BlockBox slice(BlockBox b, V3 side, float depth) {
    int axis = side.x ? 0 : side.y ? 1 : 2;
    if (side[axis] < 0)
        b.hi[axis] = depth;
    else
        b.lo[axis] = 1 - depth;
    return b;
}

std::vector<BlockBox> makeShape(Id id) {
    if (!id)
        return {};
    auto path = base(nameOf(id));
    if (!path.startsWith("minecraft:"))
        return {cube};
    path.remove(0, 10);
    static const QSet<QString> clear = {
        "cave_air",       "void_air",      "light",          "structure_void", "water",
        "lava",           "bubble_column", "short_grass",    "tall_grass",     "short_dry_grass",
        "tall_dry_grass", "fern",          "large_fern",     "dead_bush",      "seagrass",
        "tall_seagrass",  "kelp",          "kelp_plant",     "nether_sprouts", "nether_wart",
        "vine",           "glow_lichen",   "fire",           "soul_fire",      "lever",
        "redstone_wire",  "tripwire",      "tripwire_hook",  "wheat",          "potatoes",
        "carrots",        "beetroots",     "sugar_cane",     "bush",           "dandelion",
        "poppy",          "cornflower",    "oxeye_daisy",    "allium",         "azure_bluet",
        "sunflower",      "lilac",         "rose_bush",      "peony",          "lily_of_the_valley",
        "blue_orchid",    "pink_petals",   "wildflowers",    "leaf_litter",    "hanging_roots",
        "resin_clump",    "sculk_vein",    "brown_mushroom", "red_mushroom",   "cobweb",
        "torchflower"};
    if (clear.contains(path) || path.endsWith("torch") || path.endsWith("rail") || path.endsWith("_banner") ||
        path.endsWith("_sign") || path.endsWith("_button") || path.endsWith("_pressure_plate") ||
        path.endsWith("_sapling") || path.endsWith("_tulip"))
        return {};
    auto props = stateDefaults(id);
    bool top = props.value("half") == "top";
    V3 up(0, 1, 0);
    if (path.endsWith("_slab")) {
        auto type = props.value("type");
        if (type != "double")
            return {slice(cube, type == "top" ? up : -up, .5f)};
    }
    if (path.endsWith("_stairs")) {
        auto base = slice(cube, top ? up : -up, .5f);
        auto rise = slice(cube, top ? -up : up, .5f);
        auto dir = facing(props);
        auto shape = props.value("shape");
        auto side = V3(-dir.z, 0, dir.x) * (shape.endsWith("left") ? -1.f : 1.f);
        auto back = slice(rise, dir, .5f);
        if (shape.startsWith("outer"))
            return {base, slice(back, side, .5f)};
        if (shape.startsWith("inner"))
            return {base, back, slice(slice(rise, -dir, .5f), side, .5f)};
        return {base, back};
    }
    bool open = props.value("open") == "true";
    if (path.endsWith("_trapdoor") && !open)
        return {slice(cube, top ? up : -up, 3.f / 16)};
    if (path.endsWith("_door") || path.endsWith("_trapdoor") || path == "ladder") {
        V3 dir = facing(props);
        if (open && path.endsWith("_door"))
            dir = V3(-dir.z, 0, dir.x) * (props.value("hinge") == "right" ? -1.f : 1.f);
        return {slice(cube, -dir, 3.f / 16)};
    }
    if (path.endsWith("_fence_gate")) {
        if (open)
            return {};
        int axis = facing(props).x ? 0 : 2;
        BlockBox gate{{0, 0, 0}, {1, 1.5f, 1}};
        gate.lo[axis] = .375f;
        gate.hi[axis] = .625f;
        return {gate};
    }
    bool wall = path.endsWith("_wall"), pane = path.endsWith("_pane") || path.endsWith("_bars");
    if (wall || pane || path.endsWith("_fence")) {
        float width = wall ? .5f : pane ? .125f : .25f, inset = (1 - width) / 2;
        BlockBox post{{inset, 0, inset}, {1 - inset, pane ? 1.f : 1.5f, 1 - inset}};
        auto connected = [&](QString side) {
            const auto v = props.value(side);
            return v == "true" || v == "low" || v == "tall";
        };
        auto x = post, z = post;
        if (connected("west"))
            x.lo.x = 0;
        if (connected("east"))
            x.hi.x = 1;
        if (connected("north"))
            z.lo.z = 0;
        if (connected("south"))
            z.hi.z = 1;
        return {x, z};
    }
    if (path.endsWith("_chest") || path == "chest")
        return {{{.0625f, 0, .0625f}, {.9375f, .875f, .9375f}}};
    if (path == "lantern" || (path.endsWith("_lantern") && props.contains("hanging"))) {
        float bottom = props.value("hanging") == "true" ? .125f : 0;
        return {{{.3125f, bottom, .3125f}, {.6875f, bottom + .5625f, .6875f}}};
    }
    if (path.endsWith("_chain") || path == "chain") {
        auto axis = props.value("axis");
        int i = axis == "x" ? 0 : axis == "z" ? 2 : 1;
        BlockBox chain{V3(.40625f), V3(.59375f)};
        chain.lo[i] = 0;
        chain.hi[i] = 1;
        return {chain};
    }
    if (path == "flower_pot" || path.startsWith("potted_"))
        return {{{.3125f, 0, .3125f}, {.6875f, .375f, .6875f}}};
    auto box = cube;
    if (path.endsWith("_bed"))
        box.hi.y = 9.f / 16;
    else if (path.endsWith("_carpet") || path == "lily_pad")
        box.hi.y = 1.f / 16;
    else if (path == "snow")
        box.hi.y = std::clamp(props.value("layers").toInt(), 1, 8) / 8.f;
    else if (path == "dirt_path" || path == "farmland")
        box.hi.y = 15.f / 16;
    else if (path == "mud" || path == "soul_sand")
        box.hi.y = 14.f / 16;
    return {box};
}

BlockBox body(V3 feet, bool crouch) {
    return {feet - V3(radius, 0, radius), feet + V3(radius, crouch ? 1.5f : 1.8f, radius)};
}

template <class Fn> void intersect(BlockBox area, Pos p, Id id, Fn fn) {
    for (auto &local : playerCollision(id)) {
        BlockBox b{V3(p) + local.lo, V3(p) + local.hi};
        auto overlap = glm::min(area.hi, b.hi) - glm::max(area.lo, b.lo);
        if (glm::all(glm::greaterThan(overlap, V3(epsilon))))
            fn(b);
    }
}

template <class Fn> void visit(const Player::Lookup &at, BlockBox area, Fn fn) {
    Box cells(glm::floor(area.lo - V3(0, .5f, 0)), glm::floor(area.hi));
    cells.each([&](Pos p) {
        if (auto id = at(p))
            intersect(area, p, id, fn);
    });
}

// Sweep a single axis at a time so a blocked component still slides along the
// wall. Query the entire swept volume, including thin panes and tall fences.
float travel(const Player &player, const Player::Lookup &at, V3 feet, int axis, float distance,
             float *rise = nullptr) {
    auto b = body(feet, player.crouching), area = b;
    (distance < 0 ? area.lo : area.hi)[axis] += distance;
    if (axis == 1 && player.floorY)
        distance = std::max(distance, *player.floorY - feet.y);
    visit(at, area, [&](BlockBox obstacle) {
        if (rise)
            *rise = std::max(*rise, obstacle.hi.y - feet.y);
        if (distance > 0)
            distance = std::min(distance, std::max(0.f, obstacle.lo[axis] - b.hi[axis]));
        else
            distance = std::max(distance, std::min(0.f, obstacle.hi[axis] - b.lo[axis]));
    });
    return distance;
}
} // namespace

const std::vector<BlockBox> &playerCollision(Id id) {
    static std::deque<std::optional<std::vector<BlockBox>>> shapes;
    if (id >= shapes.size())
        shapes.resize(id + 1);
    if (!shapes[id])
        shapes[id] = makeShape(id);
    return *shapes[id];
}

bool aimAtBlock(Assets &assets, V3 origin, V3 dir, Pos cell, Id id, float &reach, Aim &hit) {
    if (!id)
        return false;
    const V3 local = origin - V3(cell);
    bool found = false;
    auto test = [&](BlockBox box) {
        // Walls stop movement above the post, but do not own the air above it.
        box.hi = glm::min(box.hi, V3(1));
        float enter = -std::numeric_limits<float>::infinity(), exit = -enter;
        int side = -1;
        for (int i = 0; i < 3; ++i) {
            if (std::abs(dir[i]) < 1e-8f) {
                if (local[i] < box.lo[i] || local[i] >= box.hi[i])
                    return;
                continue;
            }
            float near = (box.lo[i] - local[i]) / dir[i], far = (box.hi[i] - local[i]) / dir[i];
            if (near > far)
                std::swap(near, far);
            if (near > enter) {
                side = i;
                enter = near;
            }
            exit = std::min(exit, far);
        }
        if (side < 0 || enter < 0 || enter > reach || enter >= exit)
            return;
        Pos normal{};
        normal[side] = dir[side] < 0 ? 1 : -1;
        auto point = origin + dir * enter;
        point[side] = cell[side] + (normal[side] > 0 ? box.hi[side] : box.lo[side]);
        hit = {cell, normal, point, {V3(cell) + box.lo, V3(cell) + box.hi}, id, true};
        reach = enter;
        found = true;
    };
    // Collision can differ from what the user sees, most clearly with
    // thin attachments, open gates and the gaps between fence rails.
    const auto &boxes = assets.get(id).pickBoxes;
    const auto &shapes = boxes.empty() ? playerCollision(id) : boxes;
    if (shapes.empty())
        test(cube); // Non-solid decorations must still be selectable.
    else
        for (auto shape : shapes)
            test(shape);
    return found;
}

bool Player::overlaps(Pos p, Id id) const {
    bool hit = false;
    intersect(body(feet, crouching), p, id, [&](BlockBox) { hit = true; });
    return hit;
}

bool Player::recover(const Lookup &at) {
    auto p = feet;
    if (floorY)
        p.y = std::max(p.y, float(*floorY));
    // Undo or a new connection can restore geometry inside the player.
    // Move just high enough to clear it, with a bound for very tall columns.
    for (int i = 0; i < 128; ++i) {
        float y = p.y;
        visit(at, body(p, crouching), [&](BlockBox b) { y = std::max(y, b.hi.y); });
        if (y == p.y) {
            if (p != feet)
                velocity = {};
            feet = p;
            grounded = !flying && travel(*this, at, feet, 1, -.01f) > -.01f;
            return true;
        }
        p.y = y;
    }
    return false;
}

void Player::step(float seconds, V3 wish, bool jump, bool sneak, bool sprint, const Lookup &at) {
    if (seconds <= 0)
        return;
    wish.y = 0;
    wish /= std::max(1.f, glm::length(wish));
    auto move = [&](V3 p, int axis, float distance) { return travel(*this, at, p, axis, distance); };
    // Keep stair, ladder and edge checks responsive even on a slow rendering frame.
    int steps = std::max(1, int(std::ceil(seconds * 100)));
    float dt = seconds / steps;
    for (int i = 0; i < steps; ++i) {
        grounded = !flying && velocity.y <= 0 && move(feet, 1, -.01f) > -.01f;
        if (sneak && !flying)
            crouching = true;
        else if (crouching && move(feet, 1, .3f) >= .3f)
            crouching = false;
        float speed = flying ? (sprint ? 17.f : 9.f) : crouching ? 1.4f : sprint ? 5.6f : 4.3f;
        float response = flying ? 14.f : grounded ? 25.f : 7.f;
        for (int axis : {0, 2})
            velocity[axis] += (wish[axis] * speed - velocity[axis]) * (response * dt);

        if (flying) {
            float climb = (int(jump) - int(sneak)) * 6.f;
            velocity.y += (climb - velocity.y) * (response * dt);
        } else {
            auto id = at(Pos(glm::floor(feet)));
            if (id && base(nameOf(id)) == "minecraft:ladder") {
                bool climb = jump || glm::dot(wish, facing(stateDefaults(id))) < -.5f;
                velocity.y = sneak ? 0.f : climb ? 3.f : -2.f;
            } else {
                if (grounded && jump)
                    velocity.y = 8.7f;
                velocity.y = std::max(-64.f, velocity.y - 30.f * dt);
            }
        }
        float vertical = move(feet, 1, velocity.y * dt);
        if (vertical != velocity.y * dt)
            velocity.y = 0;
        feet.y += vertical;
        grounded = !flying && velocity.y <= 0 && move(feet, 1, -.01f) > -.01f;
        for (int axis : {0, 2}) {
            float wanted = velocity[axis] * dt;
            if (!wanted)
                continue;
            float rise = 0;
            float actual = travel(*this, at, feet, axis, wanted, &rise);
            V3 next = feet;
            next[axis] += actual;
            if (grounded && rise > 0 && rise <= stepHeight && move(feet, 1, rise) == rise) {
                // Use exactly the required lift so a crouched player can enter
                // a 1½-cell gap above a bottom slab.
                V3 raised = feet;
                raised.y += rise;
                float across = move(raised, axis, wanted);
                if (std::abs(across) > std::abs(actual)) {
                    raised[axis] += across;
                    raised.y += move(raised, 1, -rise);
                    actual = across;
                    next = raised;
                }
            }
            if (grounded && crouching && move(next, 1, -stepHeight) == -stepHeight)
                velocity[axis] = 0;
            else {
                feet = next;
                if (actual != wanted)
                    velocity[axis] = 0;
            }
        }
    }
}
