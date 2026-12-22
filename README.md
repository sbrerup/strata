# Strata

Strata is an editor for Minecraft Java Edition builds: design and change a build on your computer, then take it into the game with Litematica or Axiom.

![Strata with Briarwind Mill open](examples/Strata.png)

This is the 2.0 preview, made for Minecraft Java 26.3. The [roadmap](ROADMAP.md) says what still has to be checked in the game.

**Jump to** [Install and open](#install-and-open) · [Your first build](#your-first-build) · [Work with Claude](#work-with-claude) · [Controls](#editor-controls) · [Building](#building) · [Play](#play-in-first-person) · [Commissions](#working-on-a-commission) · [Files and limits](#files-and-limits) · [Tests](#build-and-verification)

## Install and open

### Build on Windows

1. Install [MSYS2](https://www.msys2.org) in `C:\msys64`. Open **MSYS2 UCRT64** from the Start menu and run:

   ```sh
   pacman -S --needed mingw-w64-ucrt-x86_64-rust mingw-w64-ucrt-x86_64-gcc
   ```

2. Open PowerShell in this folder and run:

   ```powershell
   $env:PATH = "C:\msys64\ucrt64\bin;$env:PATH"
   cargo build --release
   powershell -ExecutionPolicy Bypass -File windows\install.ps1
   ```

3. Open **Strata** from the Start menu.

The first build downloads the libraries it needs. To update Strata later, repeat step 2. Strata can stay open while you install. Close and reopen it to get the new version.

The installer needs no administrator rights. It puts one program and the [Strata skill](skills/strata/SKILL.md) for agents in `%LOCALAPPDATA%\Programs\Strata`. To remove Strata, delete that folder and the shortcut in the Start menu.

For Linux, see [Build on Linux](#build-on-linux).

### If blocks are only solid colors

Strata takes block pictures from a Minecraft version that Prism Launcher or the official launcher has downloaded. Start Minecraft 26.3 once, then open Strata again. To use another client JAR, put its path in the environment variable `STRATA_CLIENT`.

## Your first build

1. Press **Ctrl+N** for an empty grid.
2. Press **/**, type `stone bricks` and press **Enter**. The block is now in your hotbar.
3. Press **B**. **Right-click** places a block, **left-click** breaks one. Hold the button and drag to draw a row. **Ctrl+Z** takes back the last click or drag.
4. Middle-drag to look around. Fly with **WASD**, go up with **Space** and down with **Shift**. If you get lost, press **F** to see the whole build.
5. For something larger, press **N**, enter two corners, click **Select** and press **G** to fill the region.
6. Press **F6** to walk through your build. Press **F6** again to come back.
7. Press **Ctrl+S** to save. Click **Export** to make a file for Litematica or Axiom.

**Help → Builder tutorial** shows four lessons beside the model: a stone room, a linked roof, a furnished shop and a walk to an upper floor. You can also [read it here](TUTORIAL.md) or [print it](output/pdf/Strata-Builder-Tutorial.pdf). **F1** lists all controls and can be searched.

## Work with Claude

You need [Claude Code](https://code.claude.com/docs/en/overview), signed in with your own subscription.

1. **Once:** choose **Plan → Local agent…** and click **Copy Claude Code setup**. Paste it into PowerShell (on Linux, a terminal) and press **Enter**.
2. Open your project in Strata. Start a new Claude Code session and say what you want, for example: *Make the roof of my open Strata project lighter.*
3. When Strata says **Agent proposal ready**, press **Ctrl+K** and look at the change in 3D. With the mouse: open **Assist** on the right and click **Review agent proposal…**.
4. Click the button that says what changes, for example **Apply 54 block changes**, or click **Discard**. One **Ctrl+Z** takes back the whole change.

Claude sees the project as it is on your screen, also what you have not saved. It can only propose. It cannot change or save your build. What it reads may be sent to its model provider. To keep agents out, turn off **Let agents connect** in the same dialog.

- [Work in the open editor](MCP.md#work-in-the-open-editor) has the details, the Claude desktop app and other agents.
- To work on files without a window, run `./target/release/strata --agent` or give your agent the [Strata skill](skills/strata/SKILL.md). See the [agent guide](MCP.md).
- [Strata Assist](ASSIST.md) also has [Codex](ASSIST.md#connect-codex) and simple [offline commands](ASSIST.md#compare-three-castles) inside the editor.
- An agent designed **File → Open example → Four Lanterns Court**. [How that was tested](AGENT_EVAL.md).

## Try a revision

**File → Open example** opens a fresh copy, so you cannot spoil anything, and selects the linked part for you. The links below lead to the same files.

| Example | What to try |
| --- | --- |
| [Gabled Cottage](examples/Gabled%20Cottage.strata) | The source of the roof is selected. Press **/**, find oak stairs and press **Enter**. Press **Ctrl+R**, choose spruce stairs, check **Match all states of this block** and click **Replace**. Then open **Parts → Review updates…**: 48 stairs change in eight copies. **Ctrl+Z** takes back the copies, a second one the source. |
| [Four Lanterns Court](examples/Four%20Lanterns%20Court.strata) | The north arch is selected. In **Assist**, choose **Offline commands** and ask *Replace dark oak log with spruce log in the Lantern arch and all copies*. It changes 28 blocks in the source and 84 in the other three arches. |
| [Suncrest Viaduct](examples/Suncrest%20Viaduct.strata) | A [12-span bridge](examples/Linked%20spans.png) of 13,344 blocks. Choose the repeated bay in **Parts**, change one material and review the updates. The gate in the middle keeps its own design. Double-click a part to frame it. |
| [Briarwind Mill](examples/Briarwind%20Mill.strata) | 9,869 blocks with working doors, a gallery and a loft. Press **Ctrl+L**, choose Y = 6 and find the doors and ladders. Click **Open in top view** to edit that layer. Press **Y** to see the whole mill again. |
| [Furnished Shop](examples/Furnished%20Shop.strata) | The roof is hidden above Y = 63. Press **J** and click a sign, a chest or a figure to change it. |

## Editor controls

These are the keys in Free cam, where Strata starts.

| Move | Keys |
| --- | --- |
| Fly | **WASD** or arrows. **Space** and **Shift**, or **Page Up** and **Page Down**, for height |
| Fly forward or back | Scroll |
| Change the flying speed | **Ctrl** + scroll |
| Look around | With Build: middle-drag or **Alt** + right-drag. With other tools: right-drag. Or **Ctrl** + arrows |
| Up or down while you drag to look | **E**, **Q** |
| Pan | With Build: **Ctrl** + middle-drag. With other tools: middle-drag |
| See the whole build or the selection | **F** |
| Reset the view | **Home** |
| Look straight from the top, front or right | **F2**, **F3**, **F4**, or click the colored axes in the view |
| Turn Free cam on or off | **F5** |

**View → Camera settings…** (**F7**) sets the mouse sensitivity (10–150%, normally 50%), the flying speed (1–64 blocks per second, normally 8) and the field of view (30–90°, normally 55°). A smaller field of view makes blocks look larger.

The camera menu at the top left of the view also has **Perspective** and **Orthographic**. There, the same drags orbit the build, scroll zooms at the pointer, and **Space** + drag pans. Hold the orbit button to fly with **WASD**, **Q** and **E**. **H** and left-drag orbits with any camera. Strata remembers the camera you choose.

| Build | Keys |
| --- | --- |
| Build, erase, paint, pick a block, fill | **B**, **E**, **P**, **I**, **K** |
| Line, box, cylinder, sphere | **L**, **U**, **C**, **O** |
| Erase with Paint, Fill or a shape | Hold **Q** (outside Free cam **Shift**) |
| Pick the block under the pointer, with its state | **Alt** + left-click |
| Draw on the grid, through other blocks | Hold **Ctrl** |
| Move the grid | **[** and **]** |
| Hide everything above the grid height | **Y** |
| Change signs, chests and furniture | **J**, then click or drag. With **Q** (outside Free cam **Shift**) the drag changes the height |
| Hotbar slot | **1**–**9** |
| Search blocks | **/**, then **Enter** for the first result, or **Down** and the arrows to browse |
| Favorite | Right-click a block in the library, or **F** on it |

| Select and change | Keys |
| --- | --- |
| Select two corners, enter exact corners, select all | **V**, **N**, **Ctrl+A** |
| Move the selection | **Alt** + arrows, **Alt** + **Page Up** or **Page Down** (outside Free cam without **Alt**), or **Ctrl+D** for exact numbers |
| Copy, cut, paste | **Ctrl+C**, **Ctrl+X**, **Ctrl+V**, then click as often as you like. **T** goes on pasting |
| Turn 90°, mirror X, mirror Z | **R**, **X**, **Z**. Works on the paste, the selection or the block in your hand |
| Fill, delete | **G**, **Delete** |
| Replace a material | **Ctrl+R** |
| Undo, redo | **Ctrl+Z**, **Ctrl+Y** or **Ctrl+Shift+Z** |
| Cancel or deselect | **Esc** |

Also useful: **Ctrl+N** new, **Ctrl+O** open, **Ctrl+S** save, **Ctrl+Shift+S** save as, **Ctrl+K** Assist, **Ctrl+G** save a part, **Ctrl+Shift+P** saved palettes, **Ctrl+M** materials, **Ctrl+Shift+M** check, **Ctrl+L** layers, **M** sounds, **F11** fullscreen. **Alt** and a letter opens a menu.

**Other keyboards.** Flying and walking use the places of the WASD keys, so on a French keyboard they are ZQSD. Commands use the letter written on the key.

## Building

### Place blocks

- The outline and the preview show what a click will do. Red means that it erases or that the place is blocked. The label at the pointer says why.
- After a click, the next preview waits until you move the pointer, so you see what you just placed.
- A drag stays on the surface where it began. From the edge of a floor it stays at the height of that floor, and dragging outward makes the floor wider. On a wall you can drag upward. One drag is one undo step. **Esc** or **Ctrl+Z** during the drag cancels it.
- Logs, stairs, slabs and similar blocks turn to fit the face you click. Aim high or low on a wall for the upper or lower half. A matching slab fills up to a whole block. A block that you picked, turned with **R** or set yourself keeps its state.
- The button beside the block in your hand opens **Block state…**, where you choose its exact form. **Use defaults** there brings automatic turning back.
- **Build → Placement settings** switches three helpers: turning blocks to the face you click, joining fences, panes and walls, and placing or erasing both halves of a door or bed. All three are on at first.
- A brush is a **Cube** or **Round**, up to 49 blocks wide. **Mirror** in the tool options repeats everything across X, Z or both, on a block or between two blocks.
- Very long jumps of a drag are skipped. Use **Line** for 512 blocks or more.
- You may build without support. **Plan → Check build…** finds what would fall or break.
- **View → Reduce motion** turns off the small animations.

### Shapes, regions and materials

- For a line, click its two ends. For a box, cylinder or sphere, click two corners. If both lie on one level, **Height / depth** in the tool options gives the third size. **Hollow** makes only the shell.
- The grid can lie flat or stand upright. Each direction keeps its own depth. **Clip Y** hides everything above the level of the flat grid, and brushes leave the hidden blocks alone.
- **Build → Shell selection** builds the six outer sides of a region.
- Fill and Replace stay inside a selection. Brushes can go past it.
- **Ctrl+R** and Paint keep the direction and shape of a block when only the material changes.
- **Build → Material mix…** spreads the blocks of your hotbar over a selection by weight. The same seed gives the same result. Doors, beds and blocks with contents are left alone.
- **Ctrl+Shift+P** saves the nine hotbar blocks under a name on this computer.

### Repeat and link

- **Build → Stack copies…** repeats a selection in one direction, with a gap if you like. **Build → Radial copies…** turns it around a point, so that it stands there two or four times. Upright circles work with full blocks and logs only.
- **Ctrl+G** saves the selection as a named part. In **Parts**, **Stack linked…** makes copies that follow it. Linked copies need empty space.
- Change the source, then click **Parts → Review updates…** to see and accept the change in every copy.
- To keep something special in one copy, protect it under **Pivot and exceptions…**. There you can also set the point that a part turns around. **Detach copy** makes one copy independent. **Forget part** removes the link and keeps the blocks.

### Large changes

All of these are in the **Build** menu. The preview follows every setting, and nothing changes until you click the button at the bottom.

| Command | What it does |
| --- | --- |
| **Resize architecture…** | Makes a wall, building or roof longer or shorter by repeating or stretching its middle. The ends stay. [Drag the green handle](examples/Resize.png) or enter **New length**. Shift-drag marks the part that may change. Linked copies can change together. |
| **Profiles, paths and grading…** | Draws roads, rails, bridges, tunnels and channels along points on a map, and shapes the ground around them. Paths stay editable. An end can follow another path with **Link**. **Fix abutments** keeps both ends of a bridge in place. Red marks places that are too steep or too low, places where water can run out, and cells that were skipped. |
| **Sculpt terrain…** | Raises, lowers, smooths or terraces the selected ground, with soil layers, water and plants. Red columns stay as they are. |
| **Waterfront district…** | Plans up to 60 houses on a quay: street width, floors, setbacks, roofs and protected places. It checks every entrance and crossing. **Trace in model** shows the way. |
| **Style library and generators…** | Makes varied buildings from your materials and one captured wall panel. A later change of the kit updates the buildings. Parts that you changed by hand need a look. |
| **Furnishings and lighting…** | Edits signs, banners, chests, armor stands, frames, paintings and displays, and finds places that are too dark. Green is the space of an object, blue its support. **Apply and next** goes along a row. |

![Shop furnishings: a sign, banner, chest, armor stand and three displays](examples/Shop%20detail.png)

### Count, check and plan

- **Material list** (**Ctrl+M**) shows the items you need, the blocks placed, and work such as tilling soil. It counts a double slab as two items and a door as one. **Export CSV…** saves the table. The item count is an estimate.
- **Check build** (**Ctrl+Shift+M**) finds unknown states, half doors and beds, missing support, loose sand and leaves that would decay. **Standalone** checks the region as if nothing were around it. It does not simulate water, redstone or every block update.
- **Layer guide** (**Ctrl+L**) shows one level at a time, for the project or a selection. Click a block to mark all like it. **Save PNG…** makes a plan such as [this roof](examples/Gabled%20Cottage%20-%20Layer%205.png) or [this mill floor](examples/Briarwind%20Mill%20-%20Layer%206.png).

## Play in first person

Click **Play** to start in front of a large build. Or point at a place and press **F6** to start there. On the mill, click **Play**, follow the path, jump up the bank and right-click the door.

| Action | Keys |
| --- | --- |
| Look, walk, sprint | Mouse or arrows, **WASD**, hold **Ctrl** |
| Walk or fly | **F** or **Space** twice |
| Jump, climb, fly up | **Space** |
| Crouch, hold on to a ladder, fly down | **Shift** |
| Break, place, pick a block | Left, right or middle click. Hold left or right to repeat |
| Open a door, trapdoor or gate | Right-click. **Shift** + right-click places a block against it |
| Hotbar, inventory | **1**–**9** or scroll, **E** or **/** |
| Extra floor on or off, back to the start | **G**, **Home** |
| Pause, go on | **Esc**, then **Esc**, **Enter** or a click |
| Undo, redo, save | **Ctrl+Z**, **Ctrl+Y**, **Ctrl+S** |
| Camera settings, controls, back to the editor | **F7**, **F1**, **F6** |

- You reach 5.5 blocks, and every click is one undo step.
- The line above the hotbar says what a click will do or what is in the way. A blue outline marks something you can open.
- Play uses the same project, hotbar and undo as the editor. Brush size, mirror and Clip Y wait until you return.
- The extra floor is never saved or exported.
- Play covers the common block shapes and support rules. Water, redstone and survival rules are not simulated.

## Working on a commission

These tools are for building on an existing site, with a client or a crew. All commands are in the **Plan** menu unless noted.

**1. Attach the site.** Choose **Survey and site changes…** in a new project and open a `.litematic`, `.bp` or `.strata` file of the site. Enter the world coordinates of its lowest corner. The site shows darker and stays read-only. Select an area and click **Protect current selection** to lock it.

**2. Place the design.** Build on the site, or use **File → Insert as clipboard…** and **Place by coordinates…**. Parts, links and furniture come along if the copy contains all of them. Dig by erasing site blocks. Delete your own block to see the site under it again. **Placement instructions…** decides what empty cells mean: **Clear gaps** digs them out, **Leave gaps untouched** keeps what is there.

**3. Compare and approve.**

- **Compare alternatives…** compares designs, prices and roofs, and under **Routes and interior** checks a walk from start to end. Say if doors and ladders count. Red marks what stops you, amber a step to try in the game. **Esc** clears the marks.
- **View → Client preview…** switches day and night and loads a resource pack. **Export → Viewport image (.png)…** saves the picture. An approval remembers the name and fingerprint of the pack, so send the pack along yourself.
- **Review and revisions…** saves named checkpoints. **Approve current** marks the design to build. You can pin comments, recall a view and restore an older design.
- **Team review…** shares your draft through a folder that others can open. Blue is their change, red a conflict. Nothing is merged until you click **Merge into draft**. The same dialog saves a selection as a component for other projects.

**4. Hand it over.**

- **Construction phases…** gives every block and every piece of furniture to a crew, finds gaps and overlaps, and saves sheets (**Print sheets to PDF…**) and lists (**Crew inventory CSV…**). Sign texts, patterns, equipment and chest contents are tasks of their own, with coordinates.
- **Export → Export site changes** writes only what differs from the site. **Export** alone writes the whole design. Strata checks the file first and shows what it finds.

**5. Follow the work.** Open **Construction progress…** and import a new, complete survey of the same place. Missing cells count as air. Strata sorts everything into complete, outstanding, different, conflict and new on site. **Issue remaining work…** makes a package without the conflicts. Click **Agree baseline…** only after you have checked the site.

**Changing installed furniture.** Litematica and Axiom cannot remove an object by pasting. Confirm the exact object with **Confirm removal** or **Confirm replacement**, then use **Save corrected copy…**. **Never paste that copy over the existing installation.** Check it separately and import a new survey.

**Practice.** The **Furnished Shop** example has an approved design and two crews. The **Waterfront** example is [a district of forty buildings](examples/Waterfront.png): open **Build → Waterfront district…**, change the quay or the street and look at the entrances before you update. The [trial kit](trials/PROTOCOL.md) has empty sites and a [timer](trials/START.html) to compare Strata with building in Creative, and [another timer](trials/assist.html) for work with and without Assist. No times of real builders have been collected yet.

## Files and limits

| File | What to know |
| --- | --- |
| `.strata` | The whole project with parts, links, survey and revisions. Reads versions 1–3. Saving replaces the file in one step, so a crash cannot leave half a file. |
| `.litematic` | Keeps separate regions, empty margins and world coordinates. Litematica skips structure void. Very scattered exports can make many small regions. Use Axiom or a smaller area for those. |
| `.bp` | Axiom blueprint with a thumbnail. Reads old and new ones. Tells cells to clear from cells to leave alone. |

- **Opening another program's file** makes an editable copy. Keep the original if it has scheduled updates, Axiom tags or data of other mods. If Strata cannot turn or mirror something safely, it stops and says why.
- **Mod folders.** **Export → Save to Litematica schematics…** and **Save to Axiom blueprints…** start in the folder of that mod. Strata looks in your newest Prism Launcher instance with Litematica or Axiom, or else in the official launcher. Start the game with the mod once, so that the folder exists.
- **Recovery.** While you have unsaved changes, Strata keeps a copy on this computer, at most every 20 seconds. After a crash or power cut the next start offers **Recover**. Your own file stays as it was until you save.
- **Undo** goes back 5,000 steps (or 50,000 sections or 256 MB of changes) and lasts until you close the project. Use checkpoints for anything longer.
- **Size.** Coordinates up to ±30 million, 150,000 sections of 16 × 16 × 16 with blocks, 32 million cells in one edit, 512 MB for a file before and after unpacking, 16 million data entries, 600 million cells in the regions of a Litematica file. Below that, your memory and graphics card decide. One edit of millions of blocks can stop the window for up to a second.
- **Pictures and searches.** Layer plans up to 512 × 512 cells and 8,192 levels, plan pictures up to 4,096 pixels a side, walks up to 1 million cells, paths up to 128 points. Night view estimates up to 32 lights and ignores walls between them.
- **Look.** 1,282 kinds of blocks from Java 26.3. Some special blocks, modded models, text, poses and glass are drawn approximately. Check those in the game.
- Strata works on files. It never changes a running world.
- Settings and favorites are in `%APPDATA%\Strata\settings.json` (Linux: `~/.config/strata/settings.json`).

You can drop a file onto the window, or start Strata with a file or with a plan to review:

```sh
./target/release/strata "examples/Gabled Cottage.strata"
./target/release/strata --review "examples/Four Lanterns Court.plan.json"
```

The commands in these guides are for Git Bash and Linux. For PowerShell, see [what to change](MCP.md#use-windows-powershell).

## Build and verification

Strata is written in Rust and needs version 1.95 or newer. `cargo build --release` makes one file, `target/release/strata` (on Windows `strata.exe`), that runs without extra libraries. On Windows it draws with DirectX 12, on Linux with Vulkan.

### Build on Linux

Nobody has built this version on Linux yet, so expect small problems. You need Rust, a C compiler, `pkg-config` and the ALSA development files. Then:

```sh
cargo build --release && sh linux/install.sh
```

This installs for your account in `~/.local` and adds Strata to the application menu. To install for everyone, use `sudo env PREFIX=/usr/local sh linux/install.sh`.

### Run the tests

```sh
cargo test --workspace
```

The tests need no window, account or Minecraft. Without Minecraft 26.3 on the computer, the comparisons with its block pictures are skipped. The tests follow the tutorial and the examples above step by step, use every tool and dialog, and compare files, pictures and edits with recorded results. The window tests use the graphics card and about 3 GB of memory. On a very busy computer a test can fail because something took too long. Then run it again by itself. While you work on the code, `cargo build --profile quick` builds faster than a release.

With Node.js (`mingw-w64-ucrt-x86_64-nodejs` in MSYS2), these check the built program as an agent uses it, and the trial timers:

```sh
for test in assistagent assistcommands assistmcp assisttrials; do node tests/$test.js ./target/release/strata; done
node tests/trials.js
```

Two checks compare Strata with Minecraft itself. They only read your Prism Launcher folder. On Windows, run them in Git Bash after `export PATH=/c/msys64/ucrt64/bin:$PATH`:

- `tests/check-states.sh` turns and mirrors every block state and compares it with Java 26.3. Mirroring a whole building swaps the sides of corner stairs and double chests on purpose, which the game does not always do for a single block.
- `tests/check-interop.sh` gives exported files to the real Litematica and Axiom. It needs a Prism instance with Litematica, MaLiLib and Axiom.

`PRISM_HOME`, `MINECRAFT_MODS` and `JAVA` choose other places. [Registry.java](tests/Registry.java) and [Items.java](tests/Items.java) make the block and item lists from the game. The [roadmap](ROADMAP.md#verification-record) has the latest results, [UX.md](UX.md) the measured speed.

The notes of the [Litematica maintainer](https://github.com/maruohon/litematica/issues/53) and an [independent Axiom converter](https://github.com/paxxxw/litematic-converter/blob/main/litematic_to_bp_converter.py) helped with the file formats.
