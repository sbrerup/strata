#include "world.h"

void stateChecks() {
    auto check = [](bool ok, const QString &label) {
        if (!ok)
            fail("State check failed: " + label);
    };
    using enum Transform;
    auto expect = [&](Id actual, QString expected) {
        check(resolvedState(actual) == resolvedState(block(expected)),
              nameOf(actual) + " should match " + expected);
    };
    // Both unconfigured library blocks and imported, fully specified blocks
    // must keep their orientation through the same clipboard operation.
    World roof;
    roof.put({0, 0, 0}, block("oak_stairs"));
    roof.put({1, 0, 0}, block("oak_stairs[facing=east,half=top,shape=outer_left,waterlogged=true]"));
    Pattern pattern;
    pattern.copy(roof, roof.bounds());
    pattern.transform(Rotate);
    expect(pattern.blocks.at({0, 0, 0}), "oak_stairs[facing=east]");
    expect(pattern.blocks.at({0, 0, 1}),
           "oak_stairs[facing=south,half=top,shape=outer_left,waterlogged=true]");

    expect(transformState(block("oak_door[half=upper]"), MirrorZ),
           "oak_door[half=upper,facing=south,hinge=right]");
    expect(transformState(block("oak_stairs[shape=inner_left]"), MirrorX), "oak_stairs[shape=inner_right]");
    expect(transformState(block("chest[type=right]"), MirrorX), "chest[type=left]");
    expect(transformState(block("spruce_log[axis=x]"), Rotate), "spruce_log[axis=z]");
    expect(transformState(block("rail"), Rotate), "rail[shape=east_west]");
    expect(transformState(block("oak_sign"), Rotate), "oak_sign[rotation=12]");
    expect(transformState(block("oak_fence[north=true]"), Rotate), "oak_fence[east=true]");
    expect(transformState(block("crafter"), Rotate), "crafter[orientation=east_up]");
    expect(transformState(block("jigsaw[orientation=down_west]"), MirrorX), "jigsaw[orientation=down_east]");

    Id source = pattern.blocks.at({0, 0, 1});
    expect(replaceState(source, block("spruce_stairs[facing=west]")),
           "spruce_stairs[facing=south,half=top,shape=outer_left,waterlogged=true]");
    expect(replaceState(source, block("spruce_slab[type=top]")), "spruce_slab[type=top,waterlogged=true]");
    expect(replaceState(source, block("oak_stairs[facing=west]")), "oak_stairs[facing=west]");
    expect(replaceState(source, block("stone")), "stone");
    expect(replaceState(block("oak_stairs"), block("spruce_stairs[half=top]")), "spruce_stairs");
    expect(replaceState(block("piston[facing=down]"), block("oak_stairs[facing=west]")),
           "oak_stairs[facing=west]");
    Id custom = block("custom:oak_stairs[detail=left]");
    check(resolvedState(custom) == custom && transformState(custom, Rotate) == custom &&
              replaceState(source, custom) == custom,
          "unknown namespaces must not inherit Minecraft defaults");

    // Baselines from Java 26.3 BlockState.rotate(CLOCKWISE_90) and
    // mirror(FRONT_BACK / LEFT_RIGHT) for all catalog defaults.
    int rotated = 0, mirroredX = 0, mirroredZ = 0;
    for (const auto &key : blockRegistry().keys()) {
        if (key == "air" || key == "void_air" || key == "cave_air" || key == "moving_piston")
            continue;
        auto id = block(key);
        const auto initial = stateDefaults(id);
        for (auto op : {Rotate, MirrorX, MirrorZ}) {
            auto next = transformState(id, op);
            if (stateDefaults(next) != initial) {
                if (op == Rotate)
                    ++rotated;
                else if (op == MirrorX)
                    ++mirroredX;
                else
                    ++mirroredZ;
            }
            if (op == Rotate && initial.value("facing") == "north")
                check(stateDefaults(next).value("facing") == "east", "rotate " + key);
            for (int i = 1; i < (op == Rotate ? 4 : 2); ++i)
                next = transformState(next, op);
            check(stateDefaults(next) == initial, "round trip " + key);
        }
    }
    check(rotated == 401 && mirroredX == 22 && mirroredZ == 393, "26.3 catalog transforms");
}
