# Strata 2.0 preview · Builder tutorial

Open **Strata** from the Start menu, or run `./target/release/strata` in the project folder. Choose **Help → Builder tutorial** to see these steps beside your model. Click a picture in the panel to enlarge it. Pick a lesson at the top, then go on with **Next step**. You can close the panel. Until you quit Strata, it opens again at the same step.

Each lesson starts with an empty project or an example. If you have unsaved work, Strata asks what to do with it. Start with the room if Strata is new to you. Or go straight to the [linked roof](#change-a-linked-roof), the [furnished shop](#revise-a-furnished-shop) or the [route check](#check-a-route).

Press **F1** for all controls. If blocks are only solid colors, Strata has not found Minecraft on this computer. Start Minecraft 26.3 once, then open Strata again. The lessons also work without the block pictures.

## Build a room

### Find your way around

Press **Ctrl+N** for an empty project. You will build a small stone room with a doorway and two windows. The tools are on the left and the blocks on the right. The nine slots at the bottom hold the blocks you use most.

Press **B** for **Build**. Point at the grid and **right-click** to place a block. Point at that block and **left-click** to break it.

To look around, drag with the middle mouse button. Fly with **WASD**, go up with **Space** and down with **Shift**. **Ctrl + scroll** changes your speed. **Home** brings you back to the start. In **F7**, a smaller field of view makes blocks look larger.

![Your goal is a stone room with two windows](tutorial/room.png)

> The count at the bottom left is back to **0 blocks**. If your keys type into the search field, press **Esc** first.

### Select the footprint and height

Press **/**, type **stone bricks** and press **Enter**. Stone Bricks is now the block in your hand. If the search finds nothing, choose **All blocks** and turn off the star.

Press **N** for **Selection bounds**. Enter `0, 0, 0` as **First corner** and `8, 4, 6` as **Opposite corner**. **Tab** goes to the next field. The columns are X, Y and Z, and Y is the height. Click **Select**.

![The corner fields and the size of the box](tutorial/bounds.png)

> The size is **9 × 5 × 7**, because both corners count. The box is still empty. A selection only marks where the next command works.

### Make a hollow shell

Choose **Build → Shell selection**. Press **F** to see all of it. Press **H** and drag with the left button to look at the walls, the floor and the roof.

To look inside, press **F2** for the view from the top. Set the **Y** field above the model to **3** and press **Esc**. Now press **Y** to hide everything higher. Press **Y** again to show it and **Home** for the normal view.

![The closed stone brick shell](tutorial/shell.png)

> The count is **210 blocks**. If it says 315, you filled the whole box. Press **Ctrl+Z** and choose **Shell selection**.

### Cut the doorway

Press **N** again. Enter `4, 1, 6` as **First corner** and `4, 2, 6` as **Opposite corner**. Click **Select**. Now only these two blocks are selected.

Press **Delete**. The opening starts one block above the ground, on top of the floor.

> The doorway is one block wide and two high. The count drops to **208**. **Ctrl+Z** takes back a mistake, **Ctrl+Shift+Z** does it again.

### Glaze the windows

Press **/**, type **glass** and press **Enter** for plain Glass. For each window, press **N**, enter both corners, click **Select** and press **G** to fill the selection.

Left window: `1, 2, 6` to `2, 3, 6`.

Right window: `6, 2, 6` to `7, 3, 6`.

![The finished room with a doorway and two windows](tutorial/room.png)

> Both windows are 2 × 2. The glass takes the place of eight bricks, so the count stays at **208**.

### Count and save

Press **Esc** to clear the selection. Press **Ctrl+M** for the **Material list** and choose **Placed blocks**. Close the list. Press **Ctrl+Shift+S** and save the room as **Stone room.strata**.

To see one layer as a drawing, press **Ctrl+L** and choose Y = 2. To look for mistakes, press **Ctrl+Shift+M**. A double-click on a finding takes you there. This room has none.

> Expect **200 Stone Bricks and 8 Glass**. If you see only 4 Glass, the list still counts the selected window. Choose **Whole project**.

## Change a linked roof

### Find the source

Choose **File → Open example → Gabled Cottage**. The roof is one slice, the source, with eight linked copies behind it. The source is selected already.

Keep it selected. Press **/**, type **oak stairs** and press **Enter**. This is the block that you want the roof to have.

![Gabled Cottage before the change, with spruce stairs](tutorial/cottage.png)

> **Oak Stairs** is the block in your hand. If the selection is gone, open **Parts** on the right and click **Roof profile**.

### Replace six stairs

Press **Ctrl+R**. The heading should be **Within selection**. Open the list and choose one of the two **minecraft:spruce_stairs** entries.

Check **Match all states of this block** to change both slopes. Leave **Preserve compatible states across materials** on, so the stairs keep their direction. Click **Replace**.

![The settings for the source slice](tutorial/replace.png)

> Before you click, it says **6 blocks will change** and **2 resulting states**. If the heading is **Across entire project**, cancel and select the source again.

### Update eight copies

Open **Parts** on the right, click **Roof profile** and then **Review updates…**. Look at the numbers and click **Update copies**.

This replaces the same area in every copy. In your own project, first protect what should stay different with **Pivot and exceptions…**.

![The question before the update shows 48 replacements](tutorial/review.png)

> Expect **48 replacements** in eight copies. With the six in the source, the roof now has **54 oak stairs**. **Ctrl+Z** takes back the copies, a second one the source.

### Export the cottage

Press **Ctrl+Shift+S** and save as **Oak cottage.strata**. This file keeps the links between the slices.

Click **Export** at the top right. Choose **Litematica (.litematic)…** or **Axiom blueprint (.bp)…** and save the file in a practice folder. **Export selection** is for a part of a build.

![The finished oak roof. All stairs kept their direction](tutorial/oak.png)

> To check the export, open it with **Ctrl+O** and press **Ctrl+M**. **Placed blocks** should show **273 blocks** with 54 Oak Stairs and 9 Oak Slab. To work on the roof again, open the **.strata** file.

## Revise a furnished shop

### Open the approved design

Choose **File → Open example → Furnished Shop**. Press **Ctrl+Shift+S** and save your own copy as **Bakery.strata**. The dark timber shell already stands on the site. The lighter bays are the design.

**Clip Y** is on at **63**. It hides the roof, so you can work inside. You will rename one floating display and take diamonds out of one chest.

![The two furnished bays inside the timber shell](tutorial/shop.png)

> Both floating displays say **Market**. Leave the second bay as it is, to compare.

### Rename one display

Press **J** for **Detail**. Click the floating **Market** beside the apple, at `3, 62, 7`. In the panel, change **Text** to **Bakery** and click **Apply**.

If you cannot hit it, press **Esc** and choose **Build → Furnishings and lighting…**. Click **Furniture** and choose **Text display · 3 62 7** from the list.

![The panel shows Market and Bakery before you apply](tutorial/display.png)

> Below the fields it says **Text Market → Bakery**. The other display and the wooden sign stay as they are. **Add text display** in the list would make a new one.

### Restock the matching chest

With **J** still on, click the chest behind the stand, at `4, 62, 5`. In **Block details**, click the diamonds in slot 8. Change the number beside them from 12 to **8** and click **Apply**.

If the stand is in the way, choose **Build → Furnishings and lighting…**, then **Block details** and **Chest · 4 62 5** from the list. With **J** you can also drag furniture to another place. Hold **Shift** while you drag to change its height, or **Q** in Free cam.

![The slots of the chest and the change from 12 to 8 diamonds](tutorial/stock.png)

> Below the slots it says **Slot 8 · count 12 → 8**. The other chest, at `13, 62, 5`, still has 12. Together that makes **20 diamonds**.

### Compare day and night

Turn the view until you see the bay well. Choose **View → Client preview…** and click **Night**. The model changes at once. Click **Apply** to keep it. **Export → Viewport image (.png)…** saves a picture. Do the same with **Day**, without moving the camera.

If you use a resource pack, load it there with **Choose ZIP…**. The pack is not part of your project file. Send it to your client separately.

![The changed bay in the night preview](tutorial/night.png)

> The display, the banner and the equipment are easy to see. Light and some models are only close to the game, so check the final look in Minecraft.

### Approve the revision

Choose **Plan → Review and revisions…** and click **Two furnished bays**. Strata compares this approved version with your changes.

Type **Bakery** in the field **Name this revision** and click **Approve current**. Close the window and press **Ctrl+S**.

![The Bakery display beside the chest](tutorial/bakery.png)

> Before you approve, it says **0 added**, **1 changed**, **0 removed** and **Entity data changed**. The changed block is the chest, the entity is the display. **Checkpoint** saves a draft. **Approve current** marks the version that the crews should build.

### Print the crew plan

Choose **Plan → Construction phases…**. The blocks belong to the **Carpenters** and the furnishings to the **Merchants**. Choose **Inventory · Merchants** on the right and scroll to the two diamond rows.

**Crew inventory CSV…** and **Print sheets to PDF…** save the lists for both crews. Then click **Cancel**, because you changed nothing here.

![The plan of the crews and the new number of diamonds](tutorial/crews.png)

> It says **68 blocks**, **20 furnishing tasks**, nothing unassigned and **0 extra claims**. The diamond rows show **8** and **12**.

### Prepare a placement file

Choose **Plan → Construction progress…** and click **Issue remaining work…**. The question names **68 blocks, 0 removals and 8 entities**. Click **Issue package**. Save the file for your mod with **.litematic…** or **.bp…**. Close the windows and press **Ctrl+S**.

Try it in a copy of your world first, where the empty shell stands. The corner of the shell is at `0, 60, 0`, the corner of the new work at `1, 61, 2`. Include entities, and do not let empty cells in the file replace blocks.

> Use one of the two formats and paste it once. Afterwards, save the whole site from the game and compare it with **Import survey…**. Strata only writes files. It never changes your world.

### Change an existing installation

You need this step only if an older version already stands on the site. Save the whole site from the game. In **Construction progress**, click **Import survey…** and check its position. Then click each row to see the old and the new values.

If a row is a sign, a display or furniture that stands there already, click **Confirm removal** or **Confirm replacement**, but only when you are sure it is the right one. **Save corrected copy…** then writes the whole corrected site to a new file. Check that file, and import a new survey when the work is done.

> **Never paste a corrected copy over what stands there.** The old and the new display would both remain.

## Check a route

### Find an entrance

Choose **File → Open example → Waterfront**, then **Build → Waterfront district…**. Leave **Open wooden doors** and **Use ladders** on.

The first 12 rows of the table are crossings. After them come the houses. House **A1** is selected already.

![House A1 is selected and both checks are clear](tutorial/access.png)

> A1 says **Clear** under **Exterior**: you can walk to the door. It says **Reachable** under **Interior**: you can get to the upper floor.

### Test the ladder

Turn off **Use ladders**. The table changes at once. The way to the door of A1 is still clear, but **Interior** now says **Blocked**.

Turn **Use ladders** on again and click **Trace in model**. The window closes and you see the way in the model. The district stays as it was. Press **Esc** to clear the line.

![The way from the street through the door and up the ladder](tutorial/route.png)

> Red shows what is in the way. Amber shows blocks that only fill a part of their cell, so nobody can be sure. Walk the way in Minecraft to be certain.

### Test your own route

First select the building and the ground in front of it. For A1, press **N**, enter `2, 0, 2` and `8, 6, 11` and click **Select**. Choose **Plan → Compare alternatives…** and then **Routes and interior**.

Enter `5, 1, 2` as **Start** and `4, 5, 8` as **End**. These are the cells where the feet are. Leave doors and ladders allowed. Click **Analyze**, then **Show in model**.

> The way has **4 ladder steps**. Turn off **Allow opening wooden doors** and click **Analyze** again: it stops at the door, at `5, 1, 5`. For your own building, select the floor and the space above the head as well.
