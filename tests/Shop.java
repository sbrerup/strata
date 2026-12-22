import java.io.FileInputStream;
import java.nio.file.Path;
import java.util.*;
import net.minecraft.server.Bootstrap;
import net.minecraft.SharedConstants;
import net.minecraft.nbt.*;
import net.minecraft.world.level.block.entity.SignText;
import net.minecraft.core.BlockPos;
import com.moulberry.axiom.blueprint.BlueprintIo;
import com.moulberry.axiom.world_modification.CompressedBlockEntity;
import com.mojang.math.Transformation;

// Run by check-interop.sh, with the same classpath as Interop.java. The argument is the folder
// that the tests of Strata filled through STRATA_FIXTURES.
class Shop {
    final boolean revised;
    Shop(boolean revised) { this.revised = revised; }
    final Set<BlockPos> tiles = new HashSet<>();
    final Map<BlockPos,String> objects = new HashMap<>();

    static void check(boolean pass, String label) {
        if (!pass)
            throw new AssertionError(label);
    }

    void tile(BlockPos p, CompoundTag data) {
        check((p.getX()==3 || p.getX()==13) && p.getY()==1 && tiles.add(p), "Tile at "+p);
        boolean edited = revised && p.getX()==13;
        switch (p.getZ()) {
            case 1 -> {
                var front = data.getCompoundOrEmpty("front_text").getListOrEmpty("messages");
                var back = data.getCompoundOrEmpty("back_text").getListOrEmpty("messages");
                check(front.getStringOr(0,"").equals(edited?"East gate":"West gate") &&
                    back.getStringOr(0,"").equals("Shop"), "Sign");
            }
            case 2 -> {
                var layer = data.getListOrEmpty("patterns").getCompoundOrEmpty(0);
                check(layer.getStringOr("pattern","").equals("minecraft:cross")
                    && layer.getStringOr("color","").equals("blue"), "Banner");
            }
            case 3 -> {
                var stack = data.getListOrEmpty("Items").getCompoundOrEmpty(0);
                check(stack.getIntOr("Slot",-1)==8 && stack.getIntOr("count",0)==(edited?24:12)
                    && stack.getStringOr("id","").equals("minecraft:diamond"), "Chest");
            }
            default -> throw new AssertionError("Unexpected tile "+p);
        }
    }

    void entity(BlockPos origin, CompoundTag data) {
        var pos = data.getListOrEmpty("Pos");
        double x = pos.getDouble(0).orElseThrow()+origin.getX();
        double y = pos.getDouble(1).orElseThrow()+origin.getY();
        double z = pos.getDouble(2).orElseThrow()+origin.getZ();
        var p = BlockPos.containing(x,y,z);
        var uuid = data.getIntArray("UUID").orElseThrow();
        check((x==2.5 || x==12.5) && y==1 && z==p.getZ()+0.5 && uuid.length==4 &&
            objects.put(p,Arrays.toString(uuid))==null, "Object at "+p);
        var id = data.getStringOr("id","");
        check(data.getListOrEmpty("Rotation").getFloatOr(0,0)==(z==2.5?135:90), "Facing at "+p);
        if (z!=2.5)
            Transformation.CODEC.parse(NbtOps.INSTANCE,data.get("transformation")).getOrThrow();
        switch (p.getZ()) {
            case 2 -> check(id.equals("minecraft:armor_stand") &&
                data.getCompoundOrEmpty("equipment").getCompoundOrEmpty("head").getStringOr("id","")
                    .equals("minecraft:iron_helmet"), "Armor stand");
            case 3 -> check(id.equals("minecraft:block_display") &&
                data.getCompoundOrEmpty("block_state").getStringOr("Name","").equals("minecraft:oak_stairs"),
                "Block display");
            case 4 -> check(id.equals("minecraft:item_display") &&
                data.getCompoundOrEmpty("item").getStringOr("id","").equals("minecraft:apple"), "Item display");
            case 5 -> check(id.equals("minecraft:text_display") &&
                data.getStringOr("text","").equals("Market"), "Text display");
            default -> throw new AssertionError("Unexpected entity "+p);
        }
    }

    static BlockPos xyz(CompoundTag t) {
        return new BlockPos(t.getIntOr("x",0), t.getIntOr("y",0), t.getIntOr("z",0));
    }

    static void decor(Collection<CompoundTag> tiles, Collection<CompoundTag> objects) {
        check(tiles.size()==2 && objects.size()==3, "Decor counts");
        Set<String> signs = new HashSet<>();
        for (var tile : tiles) {
            var line = SignText.CODEC.parse(NbtOps.INSTANCE, tile.get("front_text")).getOrThrow()
                .getMessages(false).getFirst();
            signs.add(line.getString());
            if (line.getString().equals("Market")) {
                var style = line.getStyle();
                check(style.isBold() && style.getColor().getValue()==0xFFAA00, "Gold bold lettering");
            }
        }
        check(signs.equals(Set.of("Market","Bakery")), "Consecutive signs");
        var types = List.of("minecraft:item_frame","minecraft:glow_item_frame","minecraft:painting");
        Set<Integer> seen = new HashSet<>();
        for (var object : objects) {
            int x = types.indexOf(object.getStringOr("id",""));
            check(x>=0 && seen.add(x), "Unique decor type");
            var anchor = object.getIntArray("block_pos").orElseThrow();
            check(Arrays.equals(anchor,new int[]{x,1,1}), "Hanging position "+Arrays.toString(anchor));
            if (x==2)
                check(object.getIntOr("facing",-1)==0 && object.getStringOr("variant","").equals("minecraft:kebab"), "Painting");
            else
                check(object.getIntOr("Facing",-1)==3 &&
                    object.getCompoundOrEmpty("Item").getStringOr("id","").equals("minecraft:apple"), "Wall frame");
        }
    }

    static void checkDecor(Path folder) throws Exception {
        try (var stream = new FileInputStream(folder.resolve("decor.bp").toFile())) {
            var bp = BlueprintIo.readRawBlueprint(stream);
            var limit = new CompressedBlockEntity.DecompressionLimiter(999999,false);
            List<CompoundTag> tiles = new ArrayList<>();
            for (var entry : bp.blockEntities().long2ObjectEntrySet())
                tiles.add(entry.getValue().decompress(limit));
            decor(tiles,bp.entities());
        }
        var root = NbtIo.readCompressed(folder.resolve("decor.litematic"), NbtAccounter.unlimitedHeap());
        var regions = root.getCompoundOrEmpty("Regions");
        List<CompoundTag> tiles = new ArrayList<>(), objects = new ArrayList<>();
        for (String name : regions.keySet()) {
            var region = regions.getCompoundOrEmpty(name);
            for (var t : region.getListOrEmpty("TileEntities"))
                tiles.add((CompoundTag)t);
            for (var t : region.getListOrEmpty("Entities"))
                objects.add((CompoundTag)t);
        }
        decor(tiles,objects);
        System.out.println("Both exports preserved formatted signs, two wall frames and a painting.");
    }

    static Shop checkShop(Path folder, String file, boolean revised) throws Exception {
        var axiom = new Shop(revised);
        var lite = new Shop(revised);
        try (var stream = new FileInputStream(folder.resolve(file+".bp").toFile())) {
            var bp = BlueprintIo.readRawBlueprint(stream);
            var limit = new CompressedBlockEntity.DecompressionLimiter(999999,false);
            for (var entry : bp.blockEntities().long2ObjectEntrySet())
                axiom.tile(BlockPos.of(entry.getLongKey()),entry.getValue().decompress(limit));
            for (var entity : bp.entities())
                axiom.entity(BlockPos.ZERO,entity);
        }
        var root = NbtIo.readCompressed(folder.resolve(file+".litematic"), NbtAccounter.unlimitedHeap());
        var regions = root.getCompoundOrEmpty("Regions");
        for (String name : regions.keySet()) {
            var region = regions.getCompoundOrEmpty(name);
            var origin = xyz(region.getCompoundOrEmpty("Position"));
            for (var t : region.getListOrEmpty("TileEntities")) {
                var tile = (CompoundTag)t;
                lite.tile(origin.offset(xyz(tile)),tile);
            }
            for (var t : region.getListOrEmpty("Entities"))
                lite.entity(origin,(CompoundTag)t);
        }
        check(axiom.tiles.size()==6 && axiom.tiles.equals(lite.tiles), "Tile counts");
        check(axiom.objects.size()==8 && new HashSet<>(axiom.objects.values()).size()==8 &&
            axiom.objects.equals(lite.objects), "Object counts and identities");
        return axiom;
    }

    public static void main(String[] args) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        var folder = Path.of(args.length==0 ? "." : args[0]);
        checkDecor(folder);
        var shop = checkShop(folder, "shop", false);
        var revised = checkShop(folder, "shop-revised", true);
        check(shop.objects.equals(revised.objects), "Object identities after detail edits");
        System.out.println("Both exports preserved 6 detailed blocks, 8 objects and the east sign and stock revision.");
        System.exit(0);
    }
}
