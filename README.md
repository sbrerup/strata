# Strata 2.0 preview

Strata is a native Qt 6 and OpenGL build editor for Minecraft Java Edition. Sketch a footprint or elevation, repeat an architectural detail, revise the design, then take a measured plan or a schematic into Minecraft.

**New to Strata?** Open **Help → Builder tutorial** in the preview, read the [illustrated walkthrough](TUTORIAL.md) or [download the printable tutorial](output/pdf/Strata-Builder-Tutorial.pdf). Build a stone room, edit a linked roof, prepare a furnished shop for a crew and check a route to an upper floor.

Run `build/strata` from the project directory for this preview. On Windows you can also [install it](#build-on-windows) and open **Strata** from the Start menu. An older desktop installation can remain on 1.1. Use **Save project as** to keep a compatible original when upgrading older projects. You can pass a project, schematic or blueprint as the first argument. **Ctrl+N** starts on a blank grid. **Ctrl+O** opens a build. **File → Insert as clipboard** places another build inside the current one.

**Build in Free cam.** Press **B**, right-click to place and left-click to break. Middle-drag to look around. Fly with **WASD**, **Space** and **Shift**. Use **Ctrl + scroll** to change speed or **F7** to adjust the [camera settings](#editor-controls).

**Build in first person.** Click **Play** or point at a block and press **F6**. Press **Esc** to pause or **F6** to return to the editor with your changes. [See the Play controls](#play-in-first-person).

**[Connect Codex](ASSIST.md#connect-codex).** Press **Ctrl+K** and choose **Connect Codex**. Strata uses your local Codex sign-in with an eligible ChatGPT plan. Try **File → Open example → Gabled Cottage**, select **Roof profile** and ask for a lighter roof across all linked copies. Review the request before sending, then inspect the proposed blocks in 3D.

**[Connect Claude Code](MCP.md#set-up-mcp-once).** Choose **Plan → Local agent… → Copy Claude Code setup** and run the command once in a terminal, or [use the desktop app](MCP.md#set-up-mcp-once). Then open a project in Strata, start a new Claude session and describe a change. Claude proposes and you review. This uses your Claude Code sign-in, so a Claude subscription is enough. Strata needs no API key for it.

**[Work with an agent](MCP.md).** Run `./build/strata --agent` for offline help, use the [Strata skill](skills/strata/SKILL.md) or connect `strata --mcp --compact`. To include unsaved work, [use the project open in Strata](MCP.md#work-in-the-open-editor). Only the builder can apply a live proposal. Try the result of an [agent design trial](AGENT_EVAL.md) in **File → Open example → Four Lanterns Court**, or drop [its plan](examples/Four%20Lanterns%20Court.plan.json) on an empty grid to review the five steps.

![Strata with Briarwind Mill open](examples/Strata.png)

## Working on a commission

**Try a furnished change order.** Open **File → Open example → Furnished Shop**. The roof is clipped at Y = 63 so both display bays are visible. Press **J** and click a sign, chest or model. Review the changes, save a new approval under **Plan → Review and revisions** and check **Plan → Construction phases** for the two crews. This is a prepared example. Keep the [empty trial shop](trials/shop.strata) for timing.

![A display bay with a sign, patterned banner, chest, equipped stand and three displays](examples/Shop%20detail.png)

**Try the district.** Choose **File → Open example → Waterfront** to load a copy of the approved forty-building project. Open **Build → Waterfront district**, change the quay elevation, street width, floors or roof, then preview the affected entrances. Apply a revision and use **Plan → Review and revisions** to compare it with the original. The [builder trial kit](trials/PROTOCOL.md) contains pristine sites for a timed comparison.

![Approved waterfront in the Strata viewport](examples/Waterfront.png)

### Site and placement

1. Start a blank project and use **Plan → Survey and site changes** to attach a read-only survey. Confirm the world coordinates of the rotated minimum corner. Survey blocks render darker. Select an area and reopen the same dialog to protect it or hide the terrain.
2. Open **File → Insert as clipboard**. Keep the parts and links for a reusable module. Click in the viewport or use **Place by coordinates** to enter the minimum corner and review overlaps. A complete copied assembly carries its named regions, pivots, placements and supported furnishings. Partial selections copy only the fully contained relationships.
3. **Plan → Placement instructions** controls what empty cells in a selection mean. **Clear gaps** explicitly excavates them. **Leave gaps untouched** preserves existing site blocks. Occupied design blocks take priority. Delete a design block to reveal the survey beneath it. To remove an existing site block, erase it on the visible survey or explicitly mark its empty cell for clearing.
4. **Plan → Check build** includes survey support in contextual mode. Choose **Standalone** to ignore outside support. Standard mod exports check the exact exported region independently. When an edit breaks a retained support, inspect the affected detail and its backing. **Inspect locations** lists changes by operation and 16 × 16 × 16 section. **Frame on model** temporarily clips the view to the selected cell. A full audit runs before issuing site changes.
5. For a full, independent design use **Export**. For an installation on the original survey choose **Export → Export site changes**. The materials panel uses the site differences when a survey is attached. For an active construction job use **Construction progress** with the latest survey.

### Modeling and detailing

| Build command | How to use it |
| --- | --- |
| **Resize architecture** | Select an axis-aligned wall, building or roof. Shift-drag to mark a span in the preview. Keep the ends fixed, repeat a bay or stretch the middle. [Drag the green handle](examples/Resize.png) or enter a length, then inspect the material changes. Select the corresponding span on one linked copy to change the others. Check the preview for local exceptions and affected links. **Center linked section on resize** widens both sides. Detach only when the copies should become independent. For pitch, select the roof from eaves to ridge. |
| **Profiles, paths and grading** | Paint a cross-section or capture a selection slice, then provide path points. Saved paths retain their shapes and manual exceptions. Preview the grade, headroom and drainage warnings. Choose **Link** at either endpoint to follow another saved path during grade edits. **Snap once** copies the coordinate. Review disconnected joints. For bridges, enter **Bays** and select **Fix abutments** to hold both ends. Zero bays keeps eight-block spacing. Graded roads can add stone brick stairs along a rising centerline. |
| **Sculpt terrain** | Select a terrain volume. Preview the shape, soil layers, water openings, cut, fill and planting with a chosen biome preset. |
| **Waterfront district** | Adjust street width, quay, plots, floor limits, setbacks, materials and protected landmarks. Recalculate the preview before applying. Review exterior clearance and interior access separately. Select a row and use **Trace in model**. New grading cells include all newly occupied grading positions. The site review counts new earth-material cells across the entire proposal. These totals overlap. |
| **Style library and generators** | Capture a one-block-deep wall panel, choose materials and create seeded variations. Tune weathering by local height, exposed faces and adjacent materials in the model. Preview a kit revision or detach a selected part. Hand edits and separately resized parts need review when the kit changes. |
| **Furnishings and lighting** | Select a room or click a block with **J**. Set sign colors, bold and italic text, banner layers and inventory. Use **Apply and next** along a row. Set stand poses and equipment, place displays, or mount a wall frame or a supported 1 × 1 painting. Green shows the footprint and blue shows the support. Lighting uses the visible survey and proposal. Choose the floor below furniture or the whole site. |

### Review, collaboration and delivery

- **View → Client preview** switches day and night, loads a local resource-pack ZIP and controls detail labels. The viewport and clean PNG share the rendering settings. Check the approximation notes before approval. Revisions retain the client version, pack filename and SHA-256 fingerprint. Share the same pack separately. Night lighting estimates up to 32 nearby sources without wall occlusion. Verify special models, custom text, poses, animation and lighting in the target game.
- **Plan → Compare alternatives → Routes and interior** takes start and destination coordinates at foot level. Set whether wooden doors may open and ladders count, then choose **Analyze → Show in model**. Red identifies the obstruction and amber marks uncertain partial blocks. Press **Esc** to clear the route. The search covers up to one million cells and supports backed ladders and straight bottom stairs. Verify actual player movement on the target site.

- **Plan → Strata Assist** opens with Codex selected. Connecting checks your account. Each request requires a separate send action. You can let Codex [check drafts locally](ASSIST.md#connect-codex) during that request. Other choices include a [custom endpoint](ASSIST.md#connect-a-model) and [offline commands](ASSIST.md#compare-three-castles).
- **Plan → Local agent…** lets you review a plan file offline or set up a [local agent](MCP.md#work-in-the-open-editor) such as Claude Code. While Strata is open, agents on your computer can read the project and propose changes. Inspect them in Assist. Apply once to keep the proposal as one undoable edit. Turn off **Let agents connect** to keep agents out.
- To [prepare a blueprint or schematic](MCP.md#export-a-blueprint-or-schematic) directly from a file or plan, use `./build/strata --agent help export`. Review intentional clear cells and other warnings before approving a new file.
- **Plan → Compare alternatives** evaluates design options, prices and routes. Its offline brief and JSON import remain available for exchanging suggestions by hand.
- **Plan → Review and revisions** saves a named checkpoint with the design, camera, selected area and hotbar. Approval identifies the design to build. Pin comments to geometry, recall a view or restore a checkpoint into the current draft. Save the project to persist the archive.
- **Plan → Team review** compares branches made from the same approval. For live updates, choose a shared folder and a branch name on each machine. Strata writes a complete draft including survey and review data there while sharing is active. Blue outlines show incoming edits and red marks conflicts. Explicitly merge the changes you want. Stop sharing or change projects to disconnect. Draft files remain in the folder. The same dialog exchanges native components.
- **Plan → Construction phases** assigns construction blocks and furnishing tasks by area and crew. Choose **Separate furnishings** for dedicated crews. Sign text, patterns, objects, equipment and stock appear as separate tasks with coordinates in the PDF and CSV. Gather building materials from item rows. Reconcile equipment and stock separately. Resolve any gaps or overlaps before issuing work. Saved phase assignments also apply to remaining work.
- **Plan → Construction progress** compares a complete aligned snapshot with the last agreed site and the current design. Inspect complete, outstanding, different, conflicting and new construction. Resolve substitutions and withdrawals. Approve the revised design before issuing a package. Unresolved conflicts stay out of the package. Check placement on a disposable copy and re-survey before agreeing the new baseline.

**Changing an installation** — Import a fresh complete survey at the same anchor. Inspect the old and proposed values, including object position and contents. For an installed object, use **Confirm removal** or **Confirm replacement** only after identifying the exact occurrence. If the match is ambiguous, verify it first. **Save corrected copy** writes the complete incoming survey with the confirmed object corrections. Keep other outstanding work separate. A regular Axiom or Litematica paste cannot remove an existing object. **Never paste the complete copy over an existing installation.** Verify it separately and import a fresh survey showing the corrected counts and identities. The job stays open until verification.

## Try a revision

Choose **File → Open example** to work on a fresh copy. The example projects, mod exports and sample construction sheets are also in [examples](examples/).

| Example | What to try |
| --- | --- |
| [Gabled Cottage](examples/Gabled%20Cottage.strata) | The roof source is selected. Press **/**, search for oak stairs and press **Enter**. In **Ctrl+R**, choose spruce stairs and check **Match all states**. Replace, then open **Parts → Review updates**. You should see 48 replacements in eight copies. Undo once to reverse the copies, then again to reverse the source. |
| [Four Lanterns Court](examples/Four%20Lanterns%20Court.strata) | The north arch is selected. In **Assist → Offline commands**, ask *Replace dark oak log with spruce log in the Lantern arch and all copies*. Review 28 source changes and 84 in the other three gateways. Use **Copy plan** to take the exact proposal to an agent. |
| [Suncrest Viaduct](examples/Suncrest%20Viaduct.strata) | Open the [12-span bridge](examples/Linked%20spans.png) with its 13,344 blocks. Select the repeated span in **Parts**. Change one material in the source and review the linked updates. The independent gate keeps its own design. Double-click a part to frame it. |
| [Briarwind Mill](examples/Briarwind%20Mill.strata) | Inspect a 9,869-block site, its working entrances, gallery and loft. Open **Ctrl+L**, choose Y = 6 and locate the doors and ladders. Open the layer in top view to edit it. Press **Y** to show the whole structure again. |

## Draw and revise

1. Choose a slot with **1–9**, then click a block in the library. Press **/** to search. Try `stairs oak`. **Enter** equips the first result. To browse, press **Down**, use the arrows and press **Enter** on a tile. **F** on a tile or a right-click toggles a favorite. **Esc** returns focus to the viewport. The sliders next to the active material open the state editor. **Ctrl+Shift+P** saves and recalls named nine-slot palettes on this computer.
2. Press **B** and point at a face. **Right-click** to place the preview or **left-click** to break the block under the pointer. Drag with either button to continue along the surface where you started. From the edge of a floor, the drag stays at the floor's height, and dragging outward widens it. **Alt + left-click** samples the block and its state. Hold **Ctrl** to target the workplane through other blocks. **F2**, **F3** and **F4** align to the top, front and right planes. Use **[** and **]** to change the depth of the active plane. Each plane remembers its depth. **Clip Y** hides higher horizontal layers even in elevation.
3. Click two opposite corners for a line, box, cylinder or ellipsoid. With both corners on one plane, set the span perpendicular to it. Press **N** to enter exact bounds or dimensions. **G** fills a selection. **Shell selection** builds its six outer faces. Use the mirror controls to align X and Z symmetry on a block or between two blocks.
4. Save the project with **Ctrl+S**. Use **Export** for a mod file, the selected region or a PNG. The mod folder shortcuts open a save dialog in the detected Prism Launcher instance. Confirm the destination before saving.

### Placement feedback

- With a one-block brush, a mint outline shows what will be placed. A red outline indicates erasing or a blocked target. Read the label next to the cursor for the reason. **Ctrl** shows the grid depth and warns before replacing an occupied cell. Larger brushes and shapes can overwrite existing blocks.
- With a log equipped, right-click a side face to align its axis. Aim high or low on a wall to choose the half of a stair or slab. Right-click the exposed face of a matching slab to fill the missing half. A sampled or explicitly configured block keeps its orientation. With no selection, press **R** to rotate the preview and keep that orientation. Pick a fresh material from **All blocks** or choose **Use defaults** in the state editor to return to automatic alignment.
- A drag is one undo step. Automatically aligned stairs keep the starting direction and half, then adapt to corners along the row. **Esc** or **Ctrl+Z** while the button is down cancels that stroke and leaves the previous history intact. Release and use **Ctrl+Z** to undo a completed stroke.
- **Build → Placement settings** controls automatic alignment, fence, pane and wall connections, and pairing of doors and beds in the editor. These choices are saved on this computer. The editor allows unsupported designs. Play checks common attachment and support rules.
- **View → Reduce motion** disables placement pulses, hand swings, break fragments and walking sway. **M** or **View → Placement sounds** toggles material sounds when audio is available. Press **F1** to search controls from the editor or Play.

### Repetition and materials

- **Ctrl+G** saves the selected box as a named part. **Build → Stack copies** repeats a selection in any of six directions, with an optional gap. Unlinked copies overwrite blocks at occupied destinations. Use **Stack linked** for repeated windows, wall sections or roof profiles. Each linked copy needs an empty box, including space for openings.
- Edits stay local until **Parts → Review updates**. Inspect the per-copy counts and positions. Protect a selected area in a copy with **Pivot and exceptions**, or use **Detach copy** for an independent version. **Forget part** keeps the blocks.
- Move the selected part with **Ctrl+D** or the arrow keys. Hold **Alt** with the arrows in Free cam. Selection transforms use the minimum corner by default. Set an explicit source pivot to rotate around a fixed point. Linked copies retain their own orientation. Ordinary destination blocks can be overwritten. Paste honors explicit clears, and **Clear all gaps** extends them to the entire footprint.
- **Build → Radial copies** creates two or four positions around a pivot, including the original. The preview reports collisions. Use whole or half coordinates for both pivot axes on quarter turns. Vertical patterns support simple solid blocks and compatible pillars and logs. Unsupported rotations are refused.
- **Ctrl+R** and Paint preserve compatible properties when changing materials. Choosing another state of the same block applies that exact state. **Build → Material mix** uses weighted hotbar slots and a seed to vary surfaces across a selection. Coordinates determine the pattern. It skips paired blocks and cells with block entity data. A seed and the same slots give reproducible choices at the same coordinates.
- Flood fill and replacement respect selection bounds. Ordinary brush strokes can extend beyond them.

### Plan construction

| Command | Result |
| --- | --- |
| **Ctrl+M** | Switch between inventory estimates with item stack limits, placed block counts and actions such as tilling soil or filling water. Export the current table to CSV. A double slab uses two items. A door occupies two cells and is counted once on its lower level. |
| **Ctrl+Shift+M** | Check Java 26.3 block IDs, properties, incomplete pairs, selected gravity blocks and common missing supports. Double-click a finding to select and frame it. Check the entire project, selection or current workplane. Exports also warn about unknown or invalid states. |
| **Ctrl+L** | Step through occupied Y levels in the whole project or a selection. Click a block or legend entry to highlight its state. **Show layer below** uses gray for alignment and excludes those cells from the count. Save an annotated PNG or open the level in the editor. |

[View the cottage roof plan](examples/Gabled%20Cottage%20-%20Layer%205.png) or [inspect the mill entrance level](examples/Briarwind%20Mill%20-%20Layer%206.png). Symbols stay consistent within a chosen scope. For large footprints, select a smaller region. Maps cover up to 512 × 512 cells and 8,192 occupied levels. PNGs are limited to 4,096 pixels on each side and require readable cell labels.

Inventory totals are estimates. Check actions and unusual items before gathering supplies. Build checks do not simulate fluid spread, redstone, every neighboring block update or survival placement. Bulk edits can split pairs. Review those areas before building in-game.

### Play in first person

Click **Play** in the header or choose **View → Play in first person**. On the initial mill, follow the path, jump up the bank, then aim at the entrance and right-click to open the door. From an overview, point at a detail and press **F6** to start nearby. If the target is already within reach in Free cam, Play keeps your viewpoint.

| Action | Input |
| --- | --- |
| Look, move and sprint | Mouse or arrow keys to look, WASD to move, hold Ctrl to sprint |
| Adjust mouse sensitivity and field of view | F7 pauses Play while you change camera settings |
| Switch between walking and flying | F or double-tap Space |
| Jump, climb a ladder or fly up | Space |
| Crouch at an edge, hold a ladder or fly down | Shift |
| Break, place or sample the targeted block | Left, right or middle click. Hold left or right to repeat |
| Open or close a door, trapdoor or gate | Right-click. Shift + right-click places against it |
| Choose one of nine slots | 1–9 or scroll |
| Find a block | E or / opens the inventory. Select a slot and click a tile, or search and press Enter to equip the first match. Right-click a tile to change favorites |
| Toggle the temporary floor, return to the starting point | G, Home |
| Undo, redo, save | Ctrl+Z, Ctrl+Y or Ctrl+Shift+Z, Ctrl+S |
| Pause and release the mouse | Esc. Press Esc or Enter, or click once, to resume |
| Show controls, return to editor | F1, F6 |
| Mute or enable placement sounds | M, when audio is available |

The outlined face is within reach. Check the preview and the hint above the hotbar before clicking. They show merges, orientation, both halves of a door or bed, and obstacles such as standing in the way. A blue outline marks an object you can open or close. Hold **Shift** to preview placing against it. Play updates adjacent stairs, fences, panes and walls. Your editor brush size, symmetry and Clip Y are suspended until you return to the editor.

Play shares the project's blocks, hotbar, undo history, detail warnings and survey protections. Each click or repeat is a separate edit. The temporary floor starts at the horizontal workplane or the lowest level of the visible build, whichever is lower. It is never saved or exported. Add real supports where needed. Losing focus pauses movement and releases the mouse. Click once to resume.

Movement and placement cover common building shapes. Unmodeled solids can act like full cubes. Fluids, redstone and survival rules are not simulated. Use **Plan → Check build** before exporting.

### Editor controls

**Free cam** is the default. Use **F5** or **View → Free cam** to toggle it. Strata remembers the camera mode you choose with F5 or the camera menu. **Esc** cancels the current edit, paste or route, or clears a selection. The camera mode stays active through Esc, Home and opening a project.

Blank projects start at player eye height, facing the center of the first grid cell. On larger builds, Free cam starts near the surface at the center of the view when possible. Press **F** to frame the build or selection, or **Home** to reset the view.

- **Fly** horizontally with WASD or the arrows. **Space** rises and **Shift** descends. Page Up and Page Down also change height. Scroll to fly forward or back. **Ctrl + scroll** adjusts flight speed.
- **Look around** with Ctrl + arrows. In Build, middle-drag or Alt + right-drag to look, and Ctrl + middle-drag to pan. With other tools, right-drag to look and middle-drag to pan. While dragging to look, **Q** descends and **E** rises.
- **Adjust the camera** with **F7**, **View → Camera settings** or the speed button beside **Free cam**. Mouse sensitivity applies to all cameras and defaults to 50%. Free cam speed ranges from 1 to 64 blocks per second and defaults to 8. Free cam and Play share a vertical field of view of 55° by default. Choose a lower angle for larger blocks or a higher angle for a wider view (30°–90°). **Apply** saves these settings on this computer.

| Task | Input |
| --- | --- |
| Orbit | H then left-drag. Outside Free cam, middle-drag in Build or right-drag with other tools |
| Pan and zoom outside Free cam | Space-drag to pan, scroll to zoom at the pointer |
| Fly outside Free cam | Hold the orbit button and use WASD, Q and E |
| Frame selection or build, reset camera | F, Home |
| Change projection, align to a view | Camera menu or colored axis buttons |
| Build, erase, paint, pick, connected fill | B, E, P, I, K |
| Line, box, cylinder, ellipsoid | L, U, C, O |
| Erase with Paint, Fill or a shape | Hold Q in Free cam or Shift in other views while using the tool |
| Inspect a detail, move furniture horizontally, change height | J then click, drag, or drag with Q in Free cam or Shift in other views |
| Select two corners, edit bounds, select all | V, N, Ctrl+A |
| Move a selection | Arrows for X/Z, Page Up and Page Down for Y. Hold Alt in Free cam |
| Copy, cut, paste repeatedly | Ctrl+C, Ctrl+X, Ctrl+V then click to stamp |
| Rotate 90° around Y, mirror X or Z | R, X, Z on a paste preview, selection or equipped block |
| Fill, clear, cancel or deselect | G, Delete, Esc |
| Undo and redo | Ctrl+Z, Ctrl+Shift+Z or Ctrl+Y |
| Replace material, count materials and export CSV | Ctrl+R, Ctrl+M |
| Help, placement sounds, fullscreen | F1, M, F11 |

## Formats and limits

- **.strata** stores the complete project. The preview reads native versions 1–3. New features, placement instructions and named parts use version 3. Plain projects can still use version 1 or 2. Older editors cannot reopen version 3. Native saves use atomic replacement. Undo is session-only. Save checkpoints for durable recovery.
- **Recovery copies** protect unsaved work. While a project has unsaved changes, Strata writes a separate copy on this computer about every 20 seconds, in the background. After a crash or power cut, the next start offers to recover it. Your saved file stays as it is until you save. The copy is deleted when you save, discard the changes or close Strata normally.
- **.litematic** preserves disjoint region footprints, intentional empty margins and world-relative coordinates. Sparse exports can produce many small regions. Overlapping regions are partitioned to avoid duplicate placements. A very fragmented selection may require a smaller volume or Axiom. Litematica skips structure void.
- **.bp** reads legacy and current blueprint palettes. Exports distinguish intentional clear cells from skipped cells and include a version 2 header and thumbnail.
- Imports open as editable copies. Keep originals for scheduled ticks, Axiom tags and specialized mod data. Compatible sign and container changes preserve data. Some transformations, including unsupported coordinate references and display reflections, stop with an explanation. The preview has no live-world write path.
- The library lists 1,282 placeable and technical block IDs from the locally installed 26.3 registry. Strata reads models and textures at runtime from a local client JAR. Set `STRATA_CLIENT` to choose another client JAR. The registry targets Java 26.3 and changing the data version does not convert IDs. Picking uses model boxes where available, then collision shapes or the full cell. Special block renderers, rotated pieces, modded models, some multipart connections and transparency are approximate. Without client assets, the renderer uses colored placeholder shapes.
- Sparse storage permits distant sections and negative coordinates. Actual capacity depends on RAM, GPU memory and exposed surfaces. Bounds include 150,000 occupied sections, 32 million cells per volume edit, 512 MiB for input and decompressed NBT, and 600 million combined imported Litematica cells. Very large imports and saves run synchronously. The editor works on builds and does not modify live Minecraft worlds.

## Builder trials

Extract the [trial kit](trials/PROTOCOL.md) as a folder and open [START.html](trials/START.html) locally. Record actual tools, timing, verification and repair work. Export JSON before closing the session. The [roadmap](ROADMAP.md) lists the automated evidence separately. No paired builder times or final in-game visual results have been collected here.

For a separate comparison of manual and assisted revisions inside Strata, open the [Assist trial](trials/assist.html) locally. Keep the repository layout so the timer can link to the original projects.

## Build and verification

Dependencies include CMake, a C++20 compiler, Ninja, Qt 6 Widgets, OpenGL Widgets, Network, SVG and Test, GLM, libzip, pkg-config and zlib. The desktop needs OpenGL 3.3 or later. Install Node.js before configuring to include the MCP and trial tests.

SDL 3.2 or newer is optional. When pkg-config finds `sdl3`, Strata enables locally synthesized placement sounds by default. Configure with `-DSTRATA_AUDIO=OFF` for a silent build without SDL.

```sh
cmake -S . -B build -G Ninja -DCMAKE_BUILD_TYPE=Release -DCMAKE_INSTALL_PREFIX="$HOME/.local"
cmake --build build -j 8
ctest --test-dir build --output-on-failure
build/strata --snapshot 1520 970 --check-ui
cmake --install build
```

### Build on Windows

Tested on Windows 11 with the free [MSYS2](https://www.msys2.org) compiler and libraries.

1. Install MSYS2 in `C:\msys64`. Open **MSYS2 UCRT64** from the Start menu and run:

   ```sh
   pacman -S --needed mingw-w64-ucrt-x86_64-{gcc,cmake,ninja,pkgconf,qt6-base,qt6-svg,glm,libzip,zlib,sdl3,nodejs}
   ```

2. Build and test in PowerShell from the project folder. The first line lasts until you close the terminal.

   ```powershell
   $env:PATH = "C:\msys64\ucrt64\bin;$env:PATH"
   cmake -S . -B build -G Ninja -DCMAKE_BUILD_TYPE=Release
   cmake --build build
   ctest --test-dir build --output-on-failure -j 4
   build\strata.exe --snapshot 1520 970 --check-ui
   ```

3. Install Strata, or update an existing installation:

   ```powershell
   powershell -ExecutionPolicy Bypass -File windows\install.ps1
   ```

The installer copies the program and its libraries to `%LOCALAPPDATA%\Programs\Strata` and adds **Strata** to the Start menu. It needs no administrator rights. You can run it while Strata is open. To uninstall, delete that folder and the shortcut.

Strata reads block textures from a Minecraft version that Prism Launcher or the official launcher has downloaded. If blocks appear as solid colors, launch Minecraft 26.3 once.

The commands in these guides use Unix shell syntax. Run them in Git Bash or see [the changes for PowerShell](MCP.md#use-windows-powershell).

### What the tests cover

CTest runs core checks and an offscreen Qt workflow. The separate snapshot test uses the graphics driver. It checks placement on all three planes, selection and clipboard transforms, undo and redo, catalog rendering, the linked cottage revision and a dense 2,048,000-block build. It generates the example exports and screenshots under `build/`.

Run `build/strata --snapshot 1366 768 --check-ui --ux-check` to exercise the compact layout, tools, keyboard navigation, menus, forms and placement previews. It saves captures under `build/ux/`. Use `--placement-timings` in place of `--ux-check` to measure click, drag and graphics costs. See the [UX review and verification notes](UX.md).

Run `build/strata --snapshot 1520 970 --check-ui --play-check` for the focused Play check. It captures the mill, a blank project, placement, paired items and blocked targets under `build/play*.png`.

Run `build/strata --snapshot 1520 970 --check-ui --assist-check` for the focused Assist walkthrough. It captures the sidebar, local agent dialog, linked roof and castle comparison, then exports the castle and both agent plans in all three formats. With Node.js available, CTest also exercises the file CLI, MCP server, offline commands and three revision targets. The live editor test needs permission to open a local socket. The Codex test runs a simulated app server and intercepts browser sign-in. These tests require no account and make no model requests. See [agent evaluation](AGENT_EVAL.md) for timings and the optional installed-client test.

Run `build/strata --snapshot 1520 970 --check-ui --tutorial-images` to check the tutorial panel, rehearse the four lessons and regenerate the walkthrough screenshots under `build/tutorial/`. The panel reads the embedded copy of [TUTORIAL.md](TUTORIAL.md).

Run `tests/check-interop.sh` after the snapshot test on this Prism installation. It uses the installed Java 25 runtime, Minecraft 26.3, Litematica, MaLiLib and Axiom to compare exported block positions and states, verify the cottage stair directions, check lantern, door and ladder support with Minecraft’s static placement rules and write fresh Axiom blueprints for re-import. The script uses the first Prism instance that has Litematica and accepts `PRISM_HOME`, `MINECRAFT_MODS` and `JAVA` overrides. Run `tests/check-states.sh` to compare rotations and reflections with the local Java 26.3 registry. On Windows, run both scripts in Git Bash. Mirroring an assembly swaps handedness on paired chests and corner stairs, which can differ from mirroring an isolated block in Java. The local metadata generators are [Registry.java](tests/Registry.java) and [Items.java](tests/Items.java). See the [roadmap](ROADMAP.md) for the next build trials.

Run `node tests/trials.js` for offline timer and scoring tests with synthetic data. To regenerate the paired starter files in a separate directory, create that directory and run `STRATA_TRIAL_KIT=/absolute/output/path build/strata -platform offscreen --test-editor`. The interop tests additionally compare all five starter sites, furnished room data, explicit clears, installed display corrections and both Waterfront packages. The editor workflow writes a sample crew PDF, CSV, native project and disposable installation copies when you set `STRATA_SHOP_FIXTURES` to an output directory.

To repeat the [survey measurements](ROADMAP.md#survey-performance), run the following in a Release build. The first command times commits and checks each result against the full audit. The second measures viewport picking and image capture separately.

```sh
STRATA_SITE_BENCHMARK=1 ctest --test-dir build -V -R workflow
build/strata --snapshot 1520 970 --check-ui --benchmark-site
```

The [Litematica maintainer's packing notes](https://github.com/maruohon/litematica/issues/53) and an [independent Axiom conversion implementation](https://github.com/paxxxw/litematic-converter/blob/main/litematic_to_bp_converter.py) informed the file layout. Compatibility checks for this installation use the mod readers directly.
