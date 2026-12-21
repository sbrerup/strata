# Strata 2.0 preview · Builder tutorial

Open **Strata** from the Start menu or launch `./build/strata` from the project folder. Choose **Help → Builder tutorial** to follow these steps beside the model. Click a picture in the panel to enlarge it. Choose a lesson from the dropdown or use **Next step** to move on. You can close the panel and return to the same step during this session.

Each lesson starts a new project or opens an example. Save any work you want to keep first. For a first build, start with the room. To practice a specific task, jump to the [linked roof](#change-a-linked-roof), [furnished shop](#revise-a-furnished-shop) or [route check](#check-a-route).

Press **F1** for controls. If blocks look like solid colors, Strata needs access to a local Minecraft Java client JAR for textures. You can still follow the coordinates and material counts.

## Build a room

### Find your way around

Save your work, then press **Ctrl+N** for a blank project. You'll build a room with a two-block doorway and two windows. The tools are on the left, the block library is on the right, and the nine slots along the bottom hold your materials.

Press **B** for Build. Point at the grid and **right-click** to place a practice block inside the outline. Aim at that block and **left-click** to break it.

In **Free cam**, the default, middle-drag to look around in Build. Fly with **WASD**, rise with **Space** and descend with **Shift**. Use **Ctrl + scroll** to change speed. Press **F7** to adjust the field of view. A lower angle makes blocks look larger.

![Your goal is a stone room with two windows](tutorial/room.png)

> The count at the bottom should return to zero. If a key types into search, press **Esc** to return to the viewport. This keeps your camera mode.

### Select the footprint and height

Press **/**, type **stone bricks** and press **Enter**. Check the active material on the right. If search is empty, choose **All blocks** and turn off the favorites star.

Press **N** for **Selection bounds**. Enter the first corner `0, 0, 0` and opposite corner `8, 4, 6`. The columns are X, Y, Z. Y is height. Both corners count. Click **Select**.

![The corner fields and resulting dimensions](tutorial/bounds.png)

> The size is **9 × 5 × 7**. The box is still empty. A selection marks the area for your next command.

### Make a hollow shell

Choose **Build → Shell selection**. Press **F** to frame the selection. Press **H** and left-drag to orbit and see the walls, floor and roof.

For a cutaway, press **F2** for the top view. Set the Y field to **3**, press **Esc** to return to the model, then press **Y** to enable **Clip Y**. Look inside, press **Y** again to turn it off and press **Home** to reset the camera.

![The closed stone brick shell](tutorial/shell.png)

> The count is **210 blocks**. If it says 315, you filled the entire volume. Undo once and use **Shell selection**.

### Cut the doorway

Press **N** again. Set **First corner** to `4, 1, 6` and **Opposite corner** to `4, 2, 6`. Click **Select**. Only this two-block column is now selected.

Press **Delete**. The opening begins one block above the floor. If needed, orbit to see the wall at Z = 6.

> The opening is one block wide and two high. The count drops to **208**. Use **Ctrl+Z** to undo a mistake and **Ctrl+Shift+Z** to redo.

### Glaze the windows

Press **/**, search for **glass** and press **Enter**. Choose plain Glass. For each window, press **N**, enter both corners, click **Select**, then press **G** to fill that selection.

For the left window, use `1, 2, 6` to `2, 3, 6`.

For the right window, use `6, 2, 6` to `7, 3, 6`.

![The finished room with a central doorway and two glazed openings](tutorial/room.png)

> Both windows are 2 × 2. Glass replaces eight bricks, so the count stays at **208**.

### Count and save

Press **Esc** to clear the last selection, then **F**. Press **Ctrl+M**. Choose **Whole project** and **Placed blocks**. Close the list and save with **Ctrl+Shift+S** as **Stone room.strata**.

For a drawing, press **Ctrl+L**, go to Y = 2 and inspect the front wall. For a build check, use **Ctrl+Shift+M**. Double-click a finding to locate it.

> Expect **200 stone bricks and 8 glass blocks**. Just four glass blocks means you're still counting a window selection.

## Change a linked roof

### Find the source

Save your room. Open **File → Open example → Gabled Cottage**. The roof has one source slice and eight linked copies. The parent **Roof profile** is already selected in **Parts**.

Keep that selection. Press **/**, search for **oak stairs** and press **Enter**. You're choosing the replacement material first.

![Gabled Cottage before replacing the spruce stairs](tutorial/cottage.png)

> You should see **Oak Stairs** as the active block. If the selection is lost, click the parent **Roof profile** in **Parts**.

### Replace six stairs

Press **Ctrl+R**. Check the heading **Within selection**. Choose either **minecraft:spruce_stairs** entry in the dropdown.

Check **Match all states of this block**. Leave **Preserve compatible states across materials** checked so the two slopes keep their facing. Confirm **Replace with Oak Stairs** and click **Replace**.

![Replacement settings for the source slice](tutorial/replace.png)

> The preview should say **6 blocks will change** and **2 resulting states**. If the heading says **Across entire project**, cancel and select the roof source again.

### Update eight copies

Open the **Parts** tab on the right. Select **Roof profile** and click **Review updates**. Review the counts before choosing **Update copies**.

This replaces matching areas in the copies. On your own project, protect intentional differences with **Pivot and exceptions** before updating.

![The linked update confirmation shows 48 replacements](tutorial/review.png)

> Expect **48 replacements** across eight copies. The six source stairs plus those 48 make **54 oak stairs**. Undo once to reverse the copy update, twice to reverse the source edit too.

### Export the cottage

Press **Esc** and **F** to see the whole cottage. Save as **Oak cottage.strata** with **Ctrl+Shift+S**. This file keeps your links.

Choose **Export → Litematica (.litematic)** or **Axiom blueprint (.bp)** at the top of the menu. **Export selection** is for sending only part of a build. Save in a practice folder.

![The completed oak roof with the stair directions preserved](tutorial/oak.png)

> Reopen the exported file with **Ctrl+O** and check **Ctrl+M → Placed blocks**. Look for **273 blocks**, including 54 oak stairs and 9 oak slabs. Reopen the native project to edit links.

## Revise a furnished shop

### Open the approved design

Save your work, then choose **File → Open example → Furnished Shop**. Press **Ctrl+Shift+S** and save a practice copy as **Bakery.strata**. The dark timber shell is a survey of the existing site. The lighter bays are your proposal.

Leave **Clip Y** on at **63**. It hides the roof so you can work inside. You'll rename one floating display and reduce the stock in one chest.

![The two furnished bays inside the surveyed timber shell](tutorial/shop.png)

> Both displays start as **Market**. Keep the second bay unchanged for comparison. The existing site is preserved in the saved project.

### Rename one display

Press **J** for **Detail**. Click the floating **Market** beside an apple. In **Furniture**, select the existing **text display** at `3, 62, 7`. Change **Text** to **Bakery**. Check the change at the bottom and click **Apply**.

If picking is difficult, clear the selection with **Esc**, then choose **Build → Furnishings and lighting → Furniture** and use the dropdown.

![The inspector comparing Market with Bakery before applying](tutorial/display.png)

> Only one display should change. **Add text display** would create another object. The wooden sign is a separate block.

### Restock the matching chest

With **J** active, click the chest behind the stand. In **Block details**, select the chest at `4, 62, 5`. Scroll to **diamond** in row 9, change **Count** from 12 to **8** and click **Apply**.

If the stand is in the way, use **Build → Furnishings and lighting → Block details**. To move furniture later, drag horizontally. To change its height, drag while holding **Q** in Free cam or **Shift** in other views.

![The item list and the change from 12 to 8 diamonds](tutorial/stock.png)

> The other chest at `13, 62, 5` still holds 12 diamonds. The two chests now hold **20 diamonds** in total.

### Compare day and night

Frame the bay by orbiting and zooming. Choose **View → Client preview**. Set **Lighting** to **Night** and click **Apply**. Use **Export → Viewport image (.png)** to save the view. Repeat with **Day** from the same camera position.

If you use a resource pack, load its ZIP in **Client preview**. Share that same pack separately with the reviewer.

![The revised bay in the night preview](tutorial/night.png)

> Check that the display, banner and equipment are visible. Light and some models are approximations. Verify the final appearance in the target game.

### Approve the revision

Choose **Plan → Review and revisions**. Select **Two furnished bays** to compare the original approval with your edits.

Look for **1 changed** and **Entity data changed**. The first is the chest. The second is the display. Enter **Bakery** in **Name this revision** and click **Approve current**. Close the dialog and press **Ctrl+S**.

![The revised Bakery display next to the stocked chest](tutorial/bakery.png)

> Expect zero added or removed blocks. A **Checkpoint** keeps a draft for comparison. **Approve current** identifies the version the crews should build.

### Print the crew plan

Open **Plan → Construction phases**. This example already assigns blocks to **Carpenters** and furnishings to **Merchants**. Pick **Inventory · Merchants** on the right. Find both diamond rows.

Choose **Crew inventory CSV** and **Print sheets to PDF** to save both crews' instructions. Close the dialog. Use **Cancel** if the assignments stayed unchanged.

![The crew audit and the revised chest quantity](tutorial/crews.png)

> Check **68 blocks**, **20 furnishing tasks**, zero unassigned work and zero extra claims. The stock rows should show **8** and **12**.

### Prepare a placement file

For this example, the survey shows an empty shell. Choose **Plan → Construction progress → Issue remaining work**. Check for **68 blocks, 0 removals and 8 entities**. Choose **Yes** to archive the package. Save one mod format and press **Ctrl+S** after closing the dialogs.

On a disposable copy of the matching site, the shell starts at `0, 60, 0` and the proposed installation starts at `1, 61, 2`. Include entities and preserve untouched cells.

> Choose one format for placement and apply it once. Import a fresh survey at the original anchor before accepting the result. Strata writes files and leaves your live world alone.

### Change an existing installation

Use this step only if a previous version is already on site. In **Construction progress**, import a complete survey of the installation. Review the exact object, its position and old and new values.

For an installed object, use **Confirm removal** or **Confirm replacement** only when the match is clear. **Save corrected copy** writes a complete corrected site. Verify that copy separately, then import a fresh survey before sign-off.

> **Never paste a corrected copy over an existing installation.** A normal additive paste can leave both the old and new displays behind.

## Check a route

### Find an entrance

Save your changes and open **File → Open example → Waterfront**. Choose **Build → Waterfront district**. Leave **Open wooden doors** and **Use ladders** checked.

Select the **A1** row by clicking its entrance coordinates. The first 12 rows are crossings. Leave the plot checkbox alone.

![The selected A1 entrance and its two access checks](tutorial/access.png)

> A1 should say **Clear** under Exterior and **Reachable** under Interior. The first describes the approach. The second checks the route to the upper landing.

### Test the ladder

Turn off **Use ladders** and choose **Preview changes**. Inspect A1 again. The street is still clear, but the upper floor is now unreachable.

Turn **Use ladders** back on and click **Preview changes**. Select A1 and choose **Trace in model**. This closes the preview without changing the district. Press **Esc** to clear the route.

![The traced route runs from the street through the doorway and up to the landing](tutorial/route.png)

> Red marks an obstruction and amber marks uncertain partial blocks. Walk the route in Minecraft to confirm headroom and movement.

### Test your own route

Use **N** to select a building and its approach. For Waterfront A1, select `2, 0, 2` to `8, 6, 11`. Open **Plan → Compare alternatives → Routes and interior**.

Enter **Start** `5, 1, 2` and **End** `4, 5, 8`. Use the player's feet coordinates. Enable wooden doors and ladders. Click **Analyze**, then **Show in model**.

> The path should include **four ladder steps**. Try disabling wooden doors to find the first stop at `5, 1, 5`. For another building, include the supporting floor and headroom in your selection.
