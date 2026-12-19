#include "player.h"

void testPlayer() {
    auto check = [](bool pass, QString name) {
        if (!pass)
            fail("Player check failed: " + name);
    };
    auto near = [](float a, float b) { return std::abs(a - b) < .001f; };
    Map<Id> terrain;
    Player::Lookup at = [&](Pos p) -> Id {
        auto it = terrain.find(p);
        return it == terrain.end() ? 0 : it->second;
    };
    const Id stone = block("stone");
    const V3 east(1, 0, 0), south(0, 0, 1);
    Player player;
    auto start = [&](bool flying = false) {
        terrain.clear();
        player = {};
        player.feet = {.5f, 0, .5f};
        player.floorY = 0;
        player.flying = flying;
    };
    auto step = [&](float t, V3 wish = {}, bool jump = false, bool sneak = false, bool sprint = false) {
        player.step(t, wish, jump, sneak, sprint, at);
    };

    start();
    player.floorY = 17;
    check(player.recover(at) && near(player.eye().y, 18.62f), "workplane and eye height");
    step(.28f, {}, true);
    check(player.feet.y > 18 && player.feet.y < 18.5f && !player.grounded, "jump height");
    step(.7f);
    check(player.grounded && near(player.feet.y, 17), "landing on a blank workplane");
    start();
    step(1, east);
    float walked = player.feet.x - .5f;
    start();
    step(1, east + south);
    check(near(glm::length(player.feet - V3(.5f, 0, .5f)), walked), "diagonal speed");
    start();
    for (int i = 0; i < 60; ++i)
        step(1.f / 60, east);
    check(std::abs(player.feet.x - .5f - walked) < .02f, "frame-rate independent walk speed");
    start();
    step(1, east, false, false, true);
    check(player.feet.x > walked + 1, "sprint");

    start(true);
    terrain[{0, 4, 0}] = stone;
    step(1, {}, true);
    check(near(player.feet.y, 2.2f) && player.velocity.y == 0, "flight stops under ceiling");
    step(.5f);
    check(near(player.feet.y, 2.2f), "hover");
    step(.6f, {}, false, true);
    check(near(player.feet.y, 0) && !player.crouching, "flight descends to grid");
    terrain[{4, 0, 0}] = block("glass_pane[north=true,south=true]");
    step(1, east, false, false, true);
    check(near(player.feet.x, 4.1375f), "fast flight stops at a thin pane");
    start();
    for (int z = 0; z < 5; ++z)
        terrain[{1, 0, z}] = stone;
    terrain[{0, 0, 1}] = block("short_grass");
    terrain[{0, 1, 2}] = block("wall_torch");
    step(1, east + south);
    check(near(player.feet.x, .7f) && player.feet.z > 3, "slide along a wall through grass and torches");

    start();
    terrain[{1, 0, 0}] = stone;
    step(.3f, east);
    check(near(player.feet.x, .7f) && !player.overlaps({1, 0, 0}, stone), "cannot walk up full block");
    step(.55f, east, true);
    check(player.feet.x > 1 && player.feet.y >= 1, "jump onto full block");
    start();
    terrain[{1, 0, 0}] = block("oak_slab");
    step(.22f, east);
    check(near(player.feet.y, .5f), "step onto bottom slab");
    check(!player.overlaps({1, 0, 0}, block("oak_slab")) &&
              player.overlaps({1, 0, 0}, block("oak_slab[type=double]")),
          "merging slabs checks player clearance");
    start();
    terrain[{1, 0, 0}] = block("oak_stairs[facing=east]");
    terrain[{2, 1, 0}] = block("oak_stairs[facing=east]");
    step(.54f, east);
    check(near(player.feet.y, 2), "walk up successive stairs");
    start();
    terrain[{1, 0, 0}] = block("oak_slab");
    terrain[{1, 2, 0}] = stone;
    step(.5f, east);
    check(near(player.feet.x, .7f), "cannot step up without headroom");
    step(.6f, east, false, true);
    step(.1f);
    check(player.crouching && player.feet.x > 1 && near(player.eye().y, 1.77f), "stay low under ceiling");
    step(1, east);
    check(!player.crouching && near(player.feet.y, 0), "stand after clearing ceiling");

    start();
    player.floorY.reset();
    terrain[{0, -1, 0}] = stone;
    step(1, -east, false, true);
    check(player.grounded && player.feet.x < -.25f && player.feet.x > -.3f, "sneak to the edge");
    terrain[{-2, -4, 0}] = stone;
    step(.3f, -east);
    check(!player.grounded && player.feet.y < -1, "walk off edge into lower terrain");
    step(.25f);
    check(near(player.feet.y, -3), "land at negative coordinates");

    start();
    terrain[{1, 0, 0}] = block("oak_door[facing=east]");
    step(.5f, east);
    check(near(player.feet.x, .7f), "closed door");
    terrain[{1, 0, 0}] = block("oak_door[facing=east,open=true]");
    step(.5f, east);
    check(player.feet.x > 2, "open door");
    start();
    terrain[{1, 0, 0}] = block("oak_fence");
    step(.6f, east, true);
    check(player.feet.x < 1.1f, "fence taller than a jump");
    start();
    for (int y = 0; y < 3; ++y)
        terrain[{0, y, 0}] = block("ladder[facing=east]");
    step(.5f, -east);
    check(near(player.feet.y, 1.5f), "climb by pushing toward ladder");
    step(.5f, {}, false, true);
    check(near(player.feet.y, 1.5f), "hold ladder");
    step(.4f, {}, true);
    check(player.feet.y > 2.5f, "climb with jump");

    start();
    terrain[{0, 0, 0}] = stone;
    terrain[{0, 1, 0}] = block("oak_slab");
    check(player.recover(at) && near(player.feet.y, 1.5f), "escape geometry restored by undo");
    check(!player.recover([&](Pos) { return stone; }), "bounded recovery in a solid column");
}
