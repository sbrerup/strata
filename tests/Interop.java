import java.io.*;
import java.nio.file.*;
import java.lang.reflect.Proxy;
import java.lang.reflect.InvocationHandler;
import net.minecraft.world.level.LevelReader;
import fi.dy.masa.malilib.util.data.tag.converter.DataConverterNbt;
import net.minecraft.server.Bootstrap;
import net.minecraft.SharedConstants;
import net.minecraft.nbt.*;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.StairBlock;
import net.minecraft.world.level.block.state.BlockState;
import java.util.HashMap;
import com.moulberry.axiom.blueprint.BlueprintIo;
import fi.dy.masa.litematica.schematic.container.LitematicaBlockStateContainer;

// Run with a local 26.3 client, libraries and mod jars on the classpath.
class Interop {
    public static void main(String[] args) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        fi.dy.masa.litematica.world.SchematicWorldHandler.INSTANCE.setDynamicRegistryManager(
            net.minecraft.core.RegistryAccess.fromRegistryOfRegistries(
                net.minecraft.core.registries.BuiltInRegistries.REGISTRY));
        excavation();
        for (String file : args)
            verify(file);
        System.exit(0);
    }

    // Ask the installed game to evaluate directly supported details on exported blocks.
    // The lookup exposes no Minecraft save, ticks, chunks or mutable world.
    static LevelReader lookup(HashMap<BlockPos, BlockState> states) {
        return (LevelReader) Proxy.newProxyInstance(Interop.class.getClassLoader(),
            new Class<?>[] { LevelReader.class }, (proxy, method, args) -> {
                if (method.getName().equals("getBlockState"))
                    return states.getOrDefault((BlockPos) args[0], Blocks.AIR.defaultBlockState());
                if (method.getName().equals("getFluidState"))
                    return states.getOrDefault((BlockPos) args[0], Blocks.AIR.defaultBlockState()).getFluidState();
                if (method.isDefault())
                    return InvocationHandler.invokeDefault(proxy, method, args);
                throw new UnsupportedOperationException(method.toString());
            });
    }

    static void excavation() {
        var states = new HashMap<BlockPos,BlockState>();
        var world = lookup(states);
        var ground = BlockPos.ZERO;
        var top = ground.above();
        var registry = net.minecraft.core.registries.BuiltInRegistries.BLOCK;
        var cases = new java.util.HashSet<>(java.util.Set.of(
            "oak_sign","rail","redstone_wire","white_carpet","flower_pot","lantern"));
        for (var block : registry) {
            if (!cases.remove(registry.getKey(block).getPath()))
                continue;
            var state = block.defaultBlockState();
            states.put(ground,Blocks.STONE.defaultBlockState());
            states.put(top,state);
            if (!state.canSurvive(world,top))
                throw new AssertionError("Invalid fixture " + state);
            states.remove(ground);
            if (state.canSurvive(world,top) != (block==Blocks.FLOWER_POT))
                throw new AssertionError("Unexpected survival after excavation " + state);
        }
        if (!cases.isEmpty()) throw new AssertionError("Missing cases " + cases);
        System.out.println("Java support checks passed for all six excavation cases.");
    }

    static int checkSupports(HashMap<BlockPos, BlockState> states) {
        var world = lookup(states);
        int checked = 0;
        for (var entry : states.entrySet()) {
            var b = entry.getValue();
            if (b.is(Blocks.LANTERN) || b.is(Blocks.LADDER) || b.is(Blocks.OAK_DOOR) || b.is(Blocks.SPRUCE_DOOR)) {
                if (!b.canSurvive(world, entry.getKey()))
                    throw new AssertionError("Unsupported " + b + " at " + entry.getKey());
                checked++;
            }
        }
        return checked;
    }

    static void verify(String file) throws Exception {
        var bp = BlueprintIo.readRawBlueprint(new FileInputStream(file + ".bp"));
        var axiom = new HashMap<BlockPos,BlockState>();
        for (var entry : bp.blocks().long2ObjectEntrySet()) {
            // Axiom encodes the section index with BlockPos.asLong rather than SectionPos.
            var origin = BlockPos.of(entry.getLongKey()).multiply(16);
            var section = entry.getValue();
            for (int y = 0; y < 16; y++)
                for (int x = 0; x < 16; x++)
                    for (int z = 0; z < 16; z++) {
                        var b = section.get(x, y, z);
                        if (!b.isAir() && !b.equals(bp.header().emptyBlockState()))
                            axiom.put(origin.offset(x,y,z), b);
                    }
        }
        int count = axiom.size();
        System.out.println(bp.header() + " read blocks " + count + " tiles " + bp.blockEntities().size());
        if (count != bp.header().blockCount())
            System.exit(1);
        try (var out = new FileOutputStream(file + ".axiom.bp")) {
            BlueprintIo.writeRaw(out, bp);
        }
        var root = NbtIo.readCompressed(Path.of(file + ".litematic"), NbtAccounter.unlimitedHeap());
        var regions = root.getCompoundOrEmpty("Regions");
        int blocks = 0;
        for (String region : regions.keySet()) {
            var nbt = regions.getCompoundOrEmpty(region);
            var pos = nbt.getCompoundOrEmpty("Position");
            var origin = new BlockPos(pos.getIntOr("x",0),pos.getIntOr("y",0),pos.getIntOr("z",0));
            var size = nbt.getCompoundOrEmpty("Size");
            int w = size.getIntOr("x", 0), h = size.getIntOr("y", 0), d = size.getIntOr("z", 0);
            var palette = DataConverterNbt.fromVanillaList(nbt.getListOrEmpty("BlockStatePalette"));
            var c = LitematicaBlockStateContainer.createFrom(
                palette, nbt.getLongArray("BlockStates").orElseThrow(), new BlockPos(w, h, d));
            for (int y = 0; y < h; y++)
                for (int x = 0; x < w; x++)
                    for (int z = 0; z < d; z++)
                        if (!c.get(x, y, z).isAir()) {
                            var key = origin.offset(x,y,z);
                            if (!c.get(x,y,z).equals(axiom.get(key)))
                                throw new AssertionError("State mismatch at " + key + " in " + file);
                            blocks++;
                        }
        }
        if (blocks != count)
            throw new AssertionError("Count mismatch in " + file);
        if (file.equals("Gabled Cottage")) {
            if (blocks != 273)
                throw new AssertionError("Incomplete cottage");
            for (int z=0;z<9;z++)
                for (int x : new int[]{0,1,2,4,5,6}) {
                    var key = new BlockPos(x, 5 + Math.min(x,6-x), z);
                    var stair = axiom.get(key);
                    if (stair == null || !stair.is(Blocks.SPRUCE_STAIRS) ||
                        stair.getValue(StairBlock.FACING) != (x < 3 ? Direction.EAST : Direction.WEST))
                        throw new AssertionError("Wrong cottage stair at " + key);
                }
        }
        int checked = checkSupports(axiom);
        if ((file.equals("Four Lanterns Court") && (blocks != 873 || checked != 20)) ||
            (file.equals("Lantern Walk") && (blocks != 723 || checked != 5)))
            throw new AssertionError("Wrong block or lantern count for " + file);
        if (checked == 0)
            throw new AssertionError("No supported details in " + file);
        System.out.println("Java placement checks passed for " + checked + " door, ladder and lantern cells");
        System.out.println("Litematica matched all " + blocks + " Axiom positions and states");
    }
}
