#include "buildplacement.h"
#include "planning.h"

void testBuildPlacement() {
    auto check = [](bool pass, QString name) {
        if (!pass)
            fail("First-person placement check failed: " + name);
    };
    World w;
    const Id stone = block("stone");
    const Pos up(0, 1, 0), east(1, 0, 0), north(0, 0, -1), target(-4, -2, 8);
    w.put(target, stone);
    auto visible = [&](Pos p) { return w.get(p); };
    auto place = [&](QString material, Pos normal, float height = .25f) {
        return planPlacement(target, normal, V3(target) + V3(.75f, height, .5f), {.1f, -.3f, -1},
                             block(material), visible);
    };
    auto props = [](BuildPlacement result) {
        if (!result.id)
            fail(result.issue);
        return stateDefaults(result.id);
    };

    check(place("stone", up).p == target + up && place("stone", up).id == stone, "place against a face");
    check(place("oak_log", up).id == block("oak_log") && props(place("oak_log", east))["axis"] == "x" &&
              props(place("oak_log[axis=x]", -north))["axis"] == "z",
          "axis follows the attachment face");
    check(props(place("oak_leaves", north))["persistent"] == "true", "persistent leaves");
    check(place("custom:oak_log[axis=y]", east).id == block("custom:oak_log[axis=y]"),
          "preserve custom material states");
    check(props(place("furnace[lit=true]", up))["facing"] == "south" &&
              props(place("furnace[lit=true]", up))["lit"] == "true",
          "face the builder and preserve non-orientation properties");
    check(props(place("chest[type=right]", up))["type"] == "single", "no orphan chest half");
    check(props(place("oak_trapdoor", east, .8f))["half"] == "top" &&
              props(place("oak_trapdoor", east))["facing"] == "east" &&
              props(place("lever", -up))["face"] == "ceiling",
          "wall and ceiling attachment");
    auto torch = place("redstone_torch[lit=false]", north);
    check(base(nameOf(torch.id)) == "minecraft:redstone_wall_torch" && props(torch)["facing"] == "north" &&
              props(torch)["lit"] == "false" && place("wall_torch[facing=east]", up).id == block("torch"),
          "wall torch and standing variants");
    check(!place("ladder", up).id && props(place("ladder", east))["facing"] == "east" &&
              !place("torch", -up).id && !place("lantern", north).id &&
              props(place("lantern", -up))["hanging"] == "true",
          "unsupported attachments rejected");
    check(base(nameOf(place("oak_sign[rotation=4]", east).id)) == "minecraft:oak_wall_sign" &&
              props(place("oak_wall_sign[facing=east]", up))["rotation"] == "0",
          "rotate standing signs toward the builder");
    check(props(place("vine", east))["west"] == "true" && props(place("glow_lichen", -up))["up"] == "true" &&
              !place("vine", up).id,
          "attach thin vegetation to the supporting face");
    check(props(place("rail", up))["shape"] == "north_south" &&
              props(planPlacement(target, up, {}, V3(east), block("rail"), visible))["shape"] == "east_west",
          "track axis follows heading");
    auto door = props(place("oak_door[half=upper]", up));
    check(door["half"] == "lower" && door["hinge"] == "right" && door["facing"] == "north" &&
              props(place("red_bed[part=head]", up))["part"] == "foot",
          "paired placement starts at lower half or foot");
    w.put(target + up * 2, stone);
    w.put(target + up + north, stone);
    check(!place("oak_door", up).id && !place("red_bed", up).id && !place("stone", north + up).id,
          "refuse obstructed pairs and invalid face normals");
    w.put(target + up, stone);
    check(!place("oak_log", up).id && w.count == 4, "preview never replaces an occupied block");
    w = World{};
    w.put(target, block("oak_slab[waterlogged=true]"));
    auto doubled = place("oak_slab", up);
    check(doubled.p == target && props(doubled)["type"] == "double" &&
              props(doubled)["waterlogged"] == "false" && place("spruce_slab", up).p == target + up &&
              place("oak_slab", -up).p == target - up && props(place("oak_slab", -up))["type"] == "top",
          "combine only matching slabs on their inside face");
    check(props(place("spruce_slab", east, .8f))["type"] == "top" &&
              props(place("spruce_slab", east))["type"] == "bottom",
          "relative click height works below zero");
    w.put(target, block("snow[layers=7]"));
    auto snow = place("snow", up);
    check(snow.p == target && props(snow)["layers"] == "8", "stack snow on the same cell");
    w.put(target, snow.id);
    check(place("snow", up).p == target + up, "respect the maximum depth of snow");

    w.put(target, stone);
    Pos step = target + up;
    w.put(step + north, block("spruce_stairs[facing=east]"));
    auto stairs = place("oak_stairs[half=top,facing=west]", up);
    check(props(stairs)["facing"] == "north" && props(stairs)["half"] == "bottom" &&
              props(stairs)["shape"] == "outer_right",
          "stair preview connects with a perpendicular neighbor");
    w.put(step, stairs.id);
    w.begin("Change corner");
    w.put(step + north, 0);
    w.put(step - north, block("stone_stairs[facing=west]"));
    updateBuildStairs(w, step + north, visible);
    w.commit();
    check(stateDefaults(w.get(step))["shape"] == "inner_left", "reflow an existing neighboring stair");
    w.undo();
    check(w.get(step) == stairs.id, "undo corner reshape with its neighbor");

    // Exercise every default catalog material on all six faces. In particular,
    // a switch between standing and wall IDs must drop inapplicable properties.
    w = World{};
    w.put(target, stone);
    for (const auto &path : blockRegistry().keys())
        for (Pos face : dirs)
            if (auto result = place(path, face); result.id)
                check(stateProblem(result.id).isEmpty(), "invalid state " + nameOf(result.id));
}
