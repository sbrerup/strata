#include "buildplacement.h"
#include "placement.h"

namespace {
using Lookup = std::function<Id(Pos)>;
const Pos up(0, 1, 0);
const QString faces[] = {"east", "west", "up", "down", "south", "north"};

QString face(Pos d) {
    for (int i = 0; i < 6; ++i)
        if (d == dirs[i])
            return faces[i];
    return {};
}

Pos heading(V3 look) {
    if (std::abs(look.x) > std::abs(look.z))
        return {look.x > 0 ? 1 : -1, 0, 0};
    return {0, 0, look.z > 0 ? 1 : -1};
}

Pos rightOf(Pos forward) {
    return {-forward.z, 0, forward.x};
}

// Prefer an outside corner at the high end. A straight run alongside
// the step takes priority over turning just one of its steps sideways.
QString stairShape(Pos p, const QString &half, const QString &facing, const Lookup &visible) {
    auto neighbor = [&](Pos q) -> QString {
        Id id = visible(q);
        if (!isBuildStair(id))
            return {};
        const auto props = stateDefaults(id);
        return props.value("half") == half ? props.value("facing") : QString{};
    };
    for (Pos forward : dirs) {
        if (forward.y || face(forward) != facing)
            continue;
        Pos right = rightOf(forward);
        for (int end : {1, -1}) {
            auto turn = neighbor(p + end * forward);
            for (Pos side : {right, -right})
                if (turn == face(side) && neighbor(p - end * side) != facing)
                    return QString(end == 1 ? "outer_" : "inner_") + (side == right ? "right" : "left");
        }
        break;
    }
    return "straight";
}

QString doorHinge(Pos p, Pos forward, V3 hitPoint, const Lookup &visible) {
    const auto right = rightOf(forward);
    auto door = [&](Pos side) {
        auto id = visible(p + side);
        return base(nameOf(id)).endsWith("_door") && stateDefaults(id).value("half") == "lower";
    };
    // Place paired doors with the hinges on the outside of the opening.
    if (door(right) != door(-right))
        return door(right) ? "left" : "right";
    auto support = [&](Pos side) {
        return int(supportsFace(visible(p + side), -side)) + int(supportsFace(visible(p + side + up), -side));
    };
    int bias = support(right) - support(-right);
    if (bias)
        return bias > 0 ? "right" : "left";
    return glm::dot(hitPoint - V3(p) - .5f, V3(right)) > 0 ? "right" : "left";
}

// Switch between floor and wall IDs without losing common properties such
// as whether a redstone torch is lit. Use only variants in the local registry.
QString mountVariant(QString path, bool wall) {
    for (QString suffix : {"torch", "hanging_sign", "sign", "banner", "skull", "head", "fan"}) {
        if (!path.endsWith(suffix))
            continue;
        auto prefix = path.chopped(suffix.size());
        if (prefix.endsWith("wall_"))
            prefix.chop(5);
        auto candidate = prefix + (wall ? "wall_" : "") + suffix;
        if (blockRegistry().contains(candidate))
            return candidate;
    }
    return path;
}
} // namespace

bool isBuildStair(Id id) {
    const auto path = base(nameOf(id));
    return path.endsWith("_stairs") && stateOptions(id).contains("shape");
}

QString placementHint(Id id) {
    const auto props = stateDefaults(id);
    if (props.contains("hinge"))
        return props.value("hinge") == "right" ? "Right hinge" : "Left hinge";
    if (props.contains("axis"))
        return props.value("axis").toUpper() + " axis";
    if (props.contains("part") && base(nameOf(id)).endsWith("_bed"))
        return "Head points " + props.value("facing");
    const auto half = props.value("half", props.value("type"));
    if (half != "top" && half != "bottom")
        return {};
    QString result = half == "top" ? "Top half" : "Bottom half";
    if (isBuildStair(id))
        result += "   ·   Facing " + props.value("facing");
    return result;
}

void updateBuildStairs(World &w, Pos changed, const Lookup &visible) {
    for (Pos offset : {Pos{}, dirs[0], dirs[1], dirs[4], dirs[5]}) {
        Pos p = changed + offset;
        Id id = w.get(p);
        if (!isBuildStair(id) || w.tile(p))
            continue;
        const auto before = stateDefaults(id);
        auto shape = stairShape(p, before.value("half"), before.value("facing"), visible);
        if (shape == before.value("shape"))
            continue;
        auto props = properties(nameOf(id));
        props["shape"] = shape;
        w.put(p, block(state(nameOf(id), props)));
    }
}

BuildPlacement planPlacement(Pos target, Pos normal, V3 hitPoint, V3 look, Id material, const Lookup &visible,
                             PlacementRules rules) {
    const bool playing = rules == PlacementRules::Play;
    const Pos p = target + normal;
    auto reject = [&](QString message) { return BuildPlacement{p, 0, message}; };
    if (!legal(p) || face(normal).isEmpty())
        return reject("Aim at a face within the project limits");
    if (!material)
        return reject("Choose a block first");

    material = placementDefault(material);
    const auto name = base(nameOf(material));
    const auto path = name.mid(10);
    const bool known = name.startsWith("minecraft:") && blockRegistry().contains(path);
    const bool wall = !normal.y;
    const bool top = normal.y < 0 || (wall && hitPoint.y - target.y > .5f);
    const bool slab = known && path.endsWith("_slab");
    const auto hit = visible(target);
    if (known && base(nameOf(hit)) == name) {
        // Aim at the exposed half-face of a matching slab to fill that cell.
        // A hit on its outside face instead starts a new layer.
        auto existing = stateDefaults(hit);
        auto type = existing.value("type");
        if (slab && ((type == "bottom" && (normal.y > 0 || (wall && top))) ||
                     (type == "top" && (normal.y < 0 || (wall && !top)))))
            return {target, block(name + "[type=double,waterlogged=false]"), {}};
        // Grow a pile in place up to the registry limit, retaining its other state.
        for (auto key : {"layers", "candles", "pickles", "eggs", "flower_amount", "segment_amount"}) {
            if (!existing.contains(key) || (path == "snow" && normal.y != 1))
                continue;
            auto next = QString::number(existing.value(key).toInt() + 1LL);
            if (stateOptions(hit).value(key).toArray().contains(next)) {
                existing[key] = next;
                return {target, block(state(name, existing)), {}};
            }
        }
    }
    if (visible(p))
        return reject("That space is occupied");
    if (!known)
        return {p, material, {}};

    const auto mounted = mountVariant(path, wall);
    const auto options = blockRegistry().value(mounted).toObject();
    auto props = properties(nameOf(material));
    if (mounted != path)
        props.removeIf([&](auto it) { return !options.contains(it.key()); });
    const auto original = props;

    const Pos forward = heading(look);
    const QString half = top ? "top" : "bottom";
    auto room = [&](Pos q) { return legal(q) && !visible(q); };
    if (slab)
        props["type"] = half;
    if (mounted == "rail" || mounted.endsWith("_rail")) {
        if (playing && !rigidTop(visible(p - up)))
            return reject("Rails need a rigid floor");
        props["shape"] = forward.x ? "east_west" : "north_south";
    }
    if (mounted == "vine" || mounted == "glow_lichen" || mounted == "resin_clump" ||
        mounted == "sculk_vein") {
        if (!options.contains(face(-normal)) || (playing && !supportsFace(hit, normal)))
            return reject("Aim at a solid attachment face");
        for (auto &side : faces)
            props.remove(side);
        props[face(-normal)] = "true";
    }
    if (options.contains("axis")) {
        QString axis = normal.x ? "x" : normal.z ? "z" : "y";
        if (!options.value("axis").toArray().contains(axis))
            axis = forward.x ? "x" : "z";
        props["axis"] = axis;
    }
    if (options.contains("rotation")) {
        // Rotation zero faces +Z. Freestanding signs turn toward the builder.
        int rotation = qRound(std::atan2(look.x, -look.z) * 8 / M_PI);
        props["rotation"] = QString::number((rotation + 16) % 16);
    }
    if (mounted.endsWith("lantern") && options.contains("hanging")) {
        bool above = supportsCenter(visible(p + up), true);
        bool below = supportsCenter(visible(p - up), false);
        if (playing && !above && !below)
            return reject("Lanterns need support above or below");
        props["hanging"] = (above && !below) || (normal.y < 0 && (above || !playing)) ? "true" : "false";
    }
    if (playing && mounted.endsWith("torch")) {
        if (wall ? !supportsFace(hit, normal) : !supportsCenter(visible(p - up), false))
            return reject("Aim at a solid side or a supported top for a torch");
    }
    if ((mounted == "ladder" || mounted == "tripwire_hook") &&
        (!wall || (playing && !supportsFace(hit, normal))))
        return reject("Aim at a solid side");
    if (mounted.endsWith("_hanging_sign")) {
        if (playing && normal.y > 0)
            return reject("Aim at a side or ceiling for a hanging sign");
    } else if (playing && (mounted.endsWith("_sign") || mounted.endsWith("_banner")) &&
               !solidSupport(visible(wall ? target : p - up)))
        return reject("Aim at a solid side or top");

    if (options.contains("facing")) {
        Pos facing = -forward;
        if (isBuildStair(material)) {
            facing = forward;
            props["half"] = half;
            props["shape"] = stairShape(p, half, face(forward), visible);
        } else if (mounted.endsWith("_door")) {
            if (playing && !room(p + up))
                return reject("Doors need two clear blocks");
            if (playing && !supportsFace(visible(p - up), up))
                return reject("Doors need a solid floor");
            facing = forward;
            props["half"] = "lower";
            props["hinge"] = doorHinge(p, forward, hitPoint, visible);
        } else if (mounted.endsWith("_bed")) {
            if (playing && !room(p + forward))
                return reject("Beds need two clear blocks");
            facing = forward;
            props["part"] = "foot";
            props["occupied"] = "false";
        } else if (mounted.endsWith("_trapdoor")) {
            props["half"] = half;
            facing = wall ? normal : -forward;
        } else if (options.contains("face")) {
            props["face"] = wall ? "wall" : normal.y > 0 ? "floor" : "ceiling";
            facing = wall ? normal : forward;
        } else if (mounted.endsWith("_wall_hanging_sign"))
            facing = rightOf(normal);
        else if (mounted.contains("wall_") || mounted == "ladder" || mounted == "tripwire_hook")
            facing = normal;
        else if (mounted.endsWith("_fence_gate") || mounted.endsWith("campfire"))
            facing = forward;
        else if (mounted == "hopper")
            facing = wall ? -normal : -up;
        else if (options.value("facing").toArray().contains("up")) {
            if (mounted == "end_rod" || mounted.endsWith("lightning_rod") ||
                mounted.endsWith("shulker_box") || mounted.endsWith("amethyst_bud") ||
                mounted == "amethyst_cluster")
                facing = normal;
            else {
                Pos gaze = std::abs(look.y) > std::max(std::abs(look.x), std::abs(look.z))
                               ? (look.y > 0 ? up : -up)
                               : forward;
                facing = mounted == "observer" ? gaze : -gaze;
            }
        }
        if (mounted.endsWith("chest") && options.contains("type"))
            props["type"] = "single";
        props["facing"] = face(facing);
    }
    // Keep an unconfigured palette block's ID when the orientation is already
    // its default. This also lets pick-block find the original hotbar slot.
    props.removeIf([&](auto it) {
        return !original.contains(it.key()) && options.value(it.key()).toArray().at(0) == it.value();
    });
    return {p, block(state(mounted, props)), {}};
}
