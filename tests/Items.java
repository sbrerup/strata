import java.io.FileWriter;
import java.util.TreeMap;
import com.google.gson.Gson;
import net.minecraft.SharedConstants;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.data.registries.VanillaRegistries;
import net.minecraft.server.Bootstrap;

// Run with the same Java client classpath as Registry.java. Store just the exceptions
// to one block ID = one item ID and a maximum stack of 64. "air" means no block item.
class Items {
    public static void main(String[] args) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        var lookup = VanillaRegistries.createWorldLookup();
        BuiltInRegistries.DATA_COMPONENT_INITIALIZERS.build(lookup).forEach(p -> p.apply());
        var aliases = new TreeMap<String, String>();
        var stacks = new TreeMap<String, Integer>();
        for (var block : BuiltInRegistries.BLOCK) {
            var id = BuiltInRegistries.BLOCK.getKey(block).getPath();
            var item = BuiltInRegistries.ITEM.getKey(block.asItem()).getPath();
            if (!id.equals(item))
                aliases.put(id, item);
            int size = block.asItem().getDefaultMaxStackSize();
            if (size != 64)
                stacks.put(item, size);
        }
        var result = new TreeMap<String, Object>();
        result.put("aliases", aliases);
        result.put("stacks", stacks);
        try (var writer = new FileWriter(args[0])) {
            new Gson().toJson(result, writer);
        }
        System.exit(0);
    }
}
