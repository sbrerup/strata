import java.io.FileInputStream;
import java.nio.file.*;
import java.util.*;
import net.minecraft.SharedConstants;
import net.minecraft.server.Bootstrap;
import net.minecraft.core.BlockPos;
import net.minecraft.nbt.*;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.phys.Vec3;
import fi.dy.masa.malilib.util.data.tag.converter.DataConverterNbt;
import fi.dy.masa.malilib.util.data.tag.util.DataTypeUtils;
import fi.dy.masa.litematica.schematic.container.LitematicaBlockStateContainer;
import com.moulberry.axiom.blueprint.BlueprintIo;

// Apply each reader's placement cells, including air, to a disposable dirt
// strip. No live game or world save is opened. Run via check-interop.sh.
class IntentPlacement {
    private final Map<BlockPos, BlockState> edits = new HashMap<>();
    private final List<Vec3> stands = new ArrayList<>();
    private final Map<Vec3, String> displays = new HashMap<>();
    private boolean marketCopy;

    private void apply(BlockPos p, BlockState state) {
        if (edits.put(p, state) != null)
            throw new AssertionError("Duplicate placement at " + p);
    }

    private void furniture(CompoundTag entity, BlockPos origin) {
        var tag = DataConverterNbt.fromVanillaCompound(entity);
        var pos = DataTypeUtils.getVec3dCodec(tag, "Pos");
        if (marketCopy && pos != null) {
            if (entity.getStringOr("id", "").equals("minecraft:text_display")) {
                var location = pos.add(origin.getX(), origin.getY(), origin.getZ());
                if (displays.put(location, entity.getStringOr("text","")) != null ||
                    entity.getListOrEmpty("Rotation").getFloatOr(0,0) != 90)
                    throw new AssertionError("Duplicate or misoriented display at " + location);
                return;
            }
            if (!entity.getCompoundOrEmpty("equipment").getCompoundOrEmpty("head")
                    .getStringOr("id","").equals("minecraft:iron_helmet"))
                throw new AssertionError("Changed the neighboring stand");
        }
        if (pos == null || !entity.getStringOr("id", "").equals("minecraft:armor_stand"))
            throw new AssertionError("Invalid armor stand");
        stands.add(pos.add(origin.getX(), origin.getY(), origin.getZ()));
    }

    private void axiom(Path path, boolean containsAir) throws Exception {
        try (var in = new FileInputStream(path.toFile())) {
            var bp = BlueprintIo.readRawBlueprint(in);
            var skip = bp.header().emptyBlockState();
            if (bp.header().containsAir() != containsAir || !skip.is(Blocks.VOID_AIR))
                throw new AssertionError("Incorrect Axiom skip state or air flag");
            for (var entry : bp.blocks().long2ObjectEntrySet()) {
                var origin = BlockPos.of(entry.getLongKey()).multiply(16);
                for (int x = 0; x < 16; ++x)
                    for (int y = 0; y < 16; ++y)
                        for (int z = 0; z < 16; ++z) {
                            var state = entry.getValue().get(x, y, z);
                            if (!state.equals(skip))
                                apply(origin.offset(x, y, z), state);
                        }
            }
            for (var entity : bp.entities())
                furniture(entity, BlockPos.ZERO);
        }
    }

    private void litematica(Path path, String name) throws Exception {
        var nbt = NbtIo.readCompressed(path, NbtAccounter.unlimitedHeap());
        var regions = nbt.getCompoundOrEmpty("Regions");
        if (name.equals("piers") && !regions.keySet().equals(Set.of("East pier", "West pier"))
            || name.equals("excavate") && !regions.keySet().equals(Set.of("Excavate")))
            throw new AssertionError("Unexpected region names " + regions.keySet());
        for (String key : regions.keySet()) {
            var r = regions.getCompoundOrEmpty(key);
            var p = r.getCompoundOrEmpty("Position");
            var origin = new BlockPos(p.getIntOr("x", 0), p.getIntOr("y", 0), p.getIntOr("z", 0));
            var size = r.getCompoundOrEmpty("Size");
            int w = size.getIntOr("x", 0), h = size.getIntOr("y", 0), d = size.getIntOr("z", 0);
            var palette = DataConverterNbt.fromVanillaList(r.getListOrEmpty("BlockStatePalette"));
            var data = LitematicaBlockStateContainer.createFrom(
                palette, r.getLongArray("BlockStates").orElseThrow(), new BlockPos(w, h, d));
            for (int x = 0; x < w; ++x)
                for (int y = 0; y < h; ++y)
                    for (int z = 0; z < d; ++z) {
                        var state = data.get(x, y, z);
                        if (!state.is(Blocks.STRUCTURE_VOID))
                            apply(origin.offset(x, y, z), state);
                    }
            for (var entity : r.getListOrEmpty("Entities"))
                furniture((CompoundTag)entity, origin);
        }
    }

    private void verify(Path dir, String name, String ext) throws Exception {
        var file = dir.resolve(name + ext);
        if (ext.equals(".bp"))
            axiom(file, !name.equals("furniture"));
        else
            litematica(file, name);
        if (name.equals("progress") || name.equals("furniture")) {
            if (!stands.equals(List.of(new Vec3(-17.5, 64, 42.5))))
                throw new AssertionError("Object duplication or offset error " + stands);
            if (name.equals("progress")) {
                if (!Objects.equals(edits.remove(new BlockPos(-19, 64, 42)), Blocks.STONE.defaultBlockState())
                    || !Objects.equals(edits.remove(new BlockPos(-16, 64, 42)), Blocks.AIR.defaultBlockState()))
                    throw new AssertionError("Package at wrong offset");
            }
        } else {
            for (int x = -4; x < 17; ++x) {
                var expected = Blocks.DIRT;
                if (name.equals("piers")) {
                    if (x == 1 || x == 11) expected = Blocks.STONE;
                    if (x == 0 || x == 2 || x == 10 || x == 12) expected = Blocks.AIR;
                } else if (x >= -2 && x <= 2)
                    expected = Blocks.AIR;
                var edit = edits.remove(new BlockPos(x, 0, 0));
                var actual = edit == null ? Blocks.DIRT.defaultBlockState() : edit;
                if (!actual.is(expected) || (edit != null && expected == Blocks.DIRT))
                    throw new AssertionError(file + " mismatch at " + x + " found " + actual);
            }
        }
        if (!edits.isEmpty()) throw new AssertionError("Off-site edit in " + file);
        System.out.println("Verified placement and surrounding cells in " + file);
    }

    private static Map<BlockPos,BlockState> readBoth(Path base, String name, boolean air) throws Exception {
        var a = new IntentPlacement();
        var l = new IntentPlacement();
        a.axiom(base.resolve(name + ".bp"), air);
        l.litematica(base.resolve(name + ".litematic"), name);
        if (!a.edits.equals(l.edits)) throw new AssertionError("Reader disagreement for " + name);
        return a.edits;
    }

    private static void waterfront(Path dir, boolean extra) throws Exception {
        var name = extra ? "waterfront-" : "waterfront-brief-";
        var original = readBoth(dir, name + "before", false);
        var design = readBoth(dir, name + "after", false);
        var changes = readBoth(dir, name + "delta", true);
        int removals = 0;
        for (var entry : changes.entrySet()) {
            var p = entry.getKey();
            var value = entry.getValue();
            if ((p.getX() >= -15 && p.getX() <= -9 && p.getY() >= -4 && p.getY() <= 10
                 && p.getZ() >= -4 && p.getZ() <= 4) || (extra && p.equals(new BlockPos(20,0,-1))))
                throw new AssertionError("Landmark edited at " + p);
            if (value.isAir()) {
                if (original.remove(p) == null)
                    throw new AssertionError("Unnecessary removal at " + p);
                removals++;
            } else if (value.equals(original.put(p,value))) {
                throw new AssertionError("Unnecessary placement at " + p);
            }
        }
        if(!original.equals(design)) throw new AssertionError("Waterfront replay mismatch");
        System.out.println((extra ? "Extra landmark" : "Published brief") + " Waterfront replay verified by both readers. " + (changes.size() - removals)
            + " placements, " + removals + " removals, " + design.size() + " final blocks.");
    }

    // Both formats are additive. Read the corrected complete copy as a
    // separate site, never as an overlay on the old installation.
    private static void market(Path dir) throws Exception {
        for (String change : List.of("delete", "rename", "move"))
            for (String ext : List.of(".bp", ".litematic")) {
                var reader = new IntentPlacement();
                reader.marketCopy = true;
                var file = dir.resolve("market-" + change + ext);
                if (ext.equals(".bp"))
                    reader.axiom(file, false);
                else
                    reader.litematica(file, change);
                for (int x = 0; x < 8; ++x)
                    if (!Blocks.STONE.defaultBlockState().equals(reader.edits.remove(new BlockPos(x, 0, 0))))
                        throw new AssertionError("Changed floor in " + file);
                var target = new Vec3(change.equals("move") ? 4.5 : 2.5, 1, .5);
                var expected = change.equals("delete") ? Map.of()
                    : Map.of(target, change.equals("rename") ? "Bakery" : "Market");
                if (!reader.edits.isEmpty() || !reader.stands.equals(List.of(new Vec3(6.5, 1, .5)))
                    || !reader.displays.equals(expected))
                    throw new AssertionError("Unexpected site in " + file + " " + reader.displays);
            }
        System.out.println("Both readers verified Market deletion, replacement and move on separate site copies.");
    }

    public static void main(String[] args) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        fi.dy.masa.litematica.world.SchematicWorldHandler.INSTANCE.setDynamicRegistryManager(
            net.minecraft.core.RegistryAccess.fromRegistryOfRegistries(
                net.minecraft.core.registries.BuiltInRegistries.REGISTRY));
        try {
            market(Path.of(args[0]));
            waterfront(Path.of(args[0]), false);
            waterfront(Path.of(args[0]), true);
            if (args.length > 1)
                for (String name : List.of("cottage","courtyard","bridge","shop","waterfront")) {
                    int count = readBoth(Path.of(args[1]), name + "-site", false).size();
                    System.out.println(name + " trial site verified by both readers with " + count + " blocks.");
                }
            for (String name : List.of("piers", "excavate", "progress", "furniture"))
                for (String ext : List.of(".bp", ".litematic"))
                    new IntentPlacement().verify(Path.of(args[0]), name, ext);
        } catch (Throwable t) {
            t.printStackTrace();
            System.exit(1);
        }
        System.exit(0);
    }
}
