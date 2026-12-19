import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Set;
import java.util.TreeMap;
import net.minecraft.SharedConstants;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.block.Mirror;
import net.minecraft.world.level.block.Rotation;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.block.state.properties.Property;

// Produce expected values directly from the installed Java client. Keep game
// logging on stdout separate from the machine-readable output.
class StateOracle {
    static <T extends Comparable<T>> String value(BlockState state, Property<T> key) {
        return key.getName(state.getValue(key));
    }

    static String name(BlockState state) {
        var id = BuiltInRegistries.BLOCK.getKey(state.getBlock()).toString();
        var props = new TreeMap<String, String>();
        for (var key : state.getProperties())
            props.put(key.getName(), key.getName() + "=" + value(state, key));
        return props.isEmpty() ? id : id + "[" + String.join(",", props.values()) + "]";
    }

    public static void main(String[] args) throws Exception {
        SharedConstants.tryDetectVersion();
        var version = SharedConstants.getCurrentVersion().name();
        if (!version.equals("26.3"))
            throw new IllegalStateException("Expected Minecraft 26.3, got " + version);
        Bootstrap.bootStrap();
        var skipped = Set.of("air", "cave_air", "void_air", "moving_piston");
        try (var out = Files.newBufferedWriter(Path.of(args[0]))) {
            for (var block : BuiltInRegistries.BLOCK) {
                if (skipped.contains(BuiltInRegistries.BLOCK.getKey(block).getPath()))
                    continue;
                for (var s : block.getStateDefinition().getPossibleStates()) {
                    out.write(String.join("\t", name(s), name(s.rotate(Rotation.CLOCKWISE_90)),
                                          name(s.mirror(Mirror.FRONT_BACK)), name(s.mirror(Mirror.LEFT_RIGHT)),
                                          s == block.defaultBlockState() ? "1" : "0"));
                    out.newLine();
                }
            }
        }
        System.exit(0);
    }
}
