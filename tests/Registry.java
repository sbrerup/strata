import java.io.*;
import java.util.*;
import net.minecraft.server.Bootstrap;
import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.world.level.EmptyBlockGetter;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.FenceGateBlock;
import net.minecraft.world.level.block.ShulkerBoxBlock;
import net.minecraft.world.level.block.SupportType;
import net.minecraft.world.level.block.state.properties.Property;
import com.google.gson.Gson;
class Registry {
    @SuppressWarnings("unchecked")
    static String value(Property key, Object v) {
        return key.getName((Comparable)v);
    }

    // Bits follow DIRS in crates/core/src/pos.rs. Horizontal bits account for exceptions to
    // fence connections. Block tags are not bound during this registry bootstrap.
    static int[] support(Block block, SortedMap<String, List<String>> props) {
        var directions = new Direction[]{Direction.EAST, Direction.WEST, Direction.UP,
                                         Direction.DOWN, Direction.SOUTH, Direction.NORTH};
        var states = block.getStateDefinition().getPossibleStates();
        int[] masks = new int[states.size()];
        for (var state : states) {
            int index = 0;
            for (var entry : props.entrySet()) {
                var key = block.getStateDefinition().getProperty(entry.getKey());
                var values = entry.getValue();
                index = index * values.size() + values.indexOf(value(key, state.getValue(key)));
            }
            boolean excluded = Block.isExceptionForConnection(state) || block instanceof ShulkerBoxBlock;
            for (int i = 0; i < directions.length; ++i) {
                var direction = directions[i];
                if (excluded && direction.getAxis().isHorizontal())
                    continue;
                if (state.isFaceSturdy(EmptyBlockGetter.INSTANCE, BlockPos.ZERO, direction))
                    masks[index] |= 1 << i;
            }
            // Block.canSupportCenter, including the unstable_bottom_center tag.
            if (state.isFaceSturdy(EmptyBlockGetter.INSTANCE, BlockPos.ZERO, Direction.UP, SupportType.CENTER))
                masks[index] |= 64;
            if (!(block instanceof FenceGateBlock) &&
                state.isFaceSturdy(EmptyBlockGetter.INSTANCE, BlockPos.ZERO, Direction.DOWN, SupportType.CENTER))
                masks[index] |= 128;
            // Signs and wall hangings use solidity, rails require a rigid rim.
            if (state.isSolid())
                masks[index] |= 256;
            if (state.isFaceSturdy(EmptyBlockGetter.INSTANCE, BlockPos.ZERO, Direction.UP, SupportType.RIGID))
                masks[index] |= 512;
        }
        return masks;
    }

    public static void main(String[] args) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        var blocks = new TreeMap<String, Object>();
        var faces = new TreeMap<String, Integer>();
        var variants = new ArrayList<List<Integer>>();
        for (var block : BuiltInRegistries.BLOCK) {
            var props = new TreeMap<String, List<String>>();
            var s = block.defaultBlockState();
            for (var key : s.getProperties()) {
                var values = new LinkedHashSet<String>();
                values.add(value(key, s.getValue(key)));
                for (var v : key.getPossibleValues())
                    values.add(value(key, v));
                props.put(key.getName(), List.copyOf(values));
            }
            var name = BuiltInRegistries.BLOCK.getKey(block).getPath();
            blocks.put(name, props);
            if (args.length > 1) {
                var masks = support(block, props);
                if (Arrays.stream(masks).anyMatch(m -> m != masks[0])) {
                    // Negative entries reference a shared state table, e.g. for all stair materials.
                    var table = Arrays.stream(masks).boxed().toList();
                    if (!variants.contains(table))
                        variants.add(table);
                    faces.put(name, -1 - variants.indexOf(table));
                } else if (masks[0] != 0)
                    faces.put(name, masks[0]);
            }
        }
        try (var w = new FileWriter(args[0])) {
            new Gson().toJson(blocks, w);
        }
        if (args.length > 1) {
            try (var w = new FileWriter(args[1])) {
                var support = new TreeMap<String, Object>();
                support.put("faces", faces);
                support.put("variants", variants);
                new Gson().toJson(support, w);
            }
        }
        System.exit(0);
    }
}
