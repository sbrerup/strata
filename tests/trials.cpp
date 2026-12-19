#include "site.h"
#include "planning.h"
#include "metadata.h"
#include "parts.h"
#include <iostream>

// Authoring starts on a proposal layer in Strata and an equivalent disposable
// terrain copy in the comparison setup. No reference solution is embedded.
void trialSites() {
    auto folder = qEnvironmentVariable("STRATA_TRIAL_KIT");
    if (folder.isEmpty())
        return;
    if (!QDir(folder).exists())
        fail("Create the trial kit directory first.");
    auto stone = block("stone"), dirt = block("dirt"), grass = block("grass_block"),
         planks = block("spruce_planks");
    for (QString key : {"cottage", "courtyard", "bridge", "shop"}) {
        World terrain;
        terrain.title = key + " site";
        QList<Box> protectedAreas;
        auto fill = [&](Box b, Id id) { b.each([&](Pos p) { terrain.put(p, id); }); };
        if (key == "cottage") {
            fill({{0, 59, 0}, {24, 59, 20}}, dirt);
            fill({{0, 60, 0}, {24, 60, 20}}, grass);
            fill({{10, 60, 0}, {14, 60, 4}}, block("gravel"));
        } else if (key == "courtyard") {
            for (int z = 0; z <= 47; z++)
                fill({{0, 60, z}, {47, 60 + z / 12, z}}, dirt);
            protectedAreas.append(Box({21, 64, 39}, {26, 70, 44}));
            fill({{21, 64, 39}, {26, 64, 44}}, stone);
            fill({{23, 65, 41}, {24, 67, 42}}, block("mossy_stone_bricks"));
        } else if (key == "bridge") {
            fill({{0, 60, 0}, {155, 60, 12}}, dirt);
            fill({{25, 61, 6}, {35, 61, 6}}, dirt);
            protectedAreas.append(Box({27, 61, 6}, {33, 61, 6}));
        } else {
            fill({{0, 60, 0}, {16, 60, 10}}, planks);
            for (int x : {0, 8, 16})
                for (int z : {0, 10})
                    fill({{x, 61, z}, {x, 65, z}}, block("stripped_spruce_log"));
            fill({{0, 66, 0}, {16, 66, 10}}, planks);
            protectedAreas.append(Box({0, 60, 0}, {16, 60, 10}));
        }
        auto bounds = terrain.bounds();
        if (checkBuild(terrain, bounds).count)
            fail("Starter site has a build finding.");
        auto path = QDir(folder).filePath(key);
        for (QString ext : {"bp", "litematic"}) {
            auto mod = path + "-site." + ext;
            writeFile(terrain, mod, bounds);
            auto copy = loadFile(mod);
            if (copy.count != terrain.count || clearCount(copy, deliveryBounds(copy)))
                fail("Unexpected site coverage.");
            terrain.visit(bounds, [&](Pos p, Id) {
                if (!metadata::sameCell(terrain, copy, p))
                    fail("Trial sites differ at " + coords(p));
            });
        }
        World start;
        start.title = key + " trial";
        attachSite(start, terrain, bounds.lo);
        for (auto b : protectedAreas)
            protectSite(start, b, true);
        writeFile(start, path + ".strata", deliveryBounds(start));
        auto reopened = loadFile(path + ".strata");
        auto survey = siteContext(reopened);
        if (!survey || reopened.count || survey->terrain.count != terrain.count ||
            survey->protectedAreas != protectedAreas)
            fail("Invalid starter project.");
        std::cout << key.toStdString() << " trial site   " << terrain.count << " original blocks\n";
    }
}
