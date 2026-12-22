# Strata roadmap · From preview to release

**Goal.** A professional builder can design, change and deliver a Minecraft Java commission in Strata faster than with their usual Creative setup, with **no trip into Creative to build or repair anything**.

Strata has a [first-person Play mode](README.md#play-in-first-person) for building and checking movement. Other programs may be used to capture a site, to place the finished work and to check it in the game. Full survival simulation and changes to a running world stay outside Strata.

**Where it stands · 22 December 2026.** Strata 2.0 stays a preview. The plan below is built, and its [automated tests](#verification-record) pass. Three things are still missing before a release:

1. **The real mods have not read the files of this version yet.** [That check](tests/check-interop.sh) needs a Minecraft instance with Litematica and Axiom.
2. **Nobody has checked a delivery in the game or on a second computer.**
3. **No builder has been timed.** Only paired sessions can show whether Strata saves time.

Nobody has built this version on Linux yet either.

## Release plan

Start with the [Furnished Shop example](examples/Furnished%20Shop.strata) to see the two crews and the approved design. Use the [empty shop](trials/shop.strata) for the real trial. The [verification record](#verification-record) lists what tests have shown. The [field trials](#how-we-will-measure-success) are separate.

| Priority | Built | Still to check by people |
| --- | --- | --- |
| 1 · Must be done before release | [Safe site changes](#safe-site-changes): follow installed objects, make a corrected copy of the site, protect what neighbors stand on. | Replace something in a disposable installation and survey it independently. |
| 2 · Must be done before release | [Client and crew handoff](#client-and-crew-handoff): furnished day and night views, resource packs, crew sheets. | A second builder rebuilds the room from the package and compares both views with the target pack. |
| 3 · Editing | [Direct editing on surveyed sites](#direct-editing-on-surveyed-sites): select, drag and change in the view, review in groups. | Time whole sessions of building and revising. |
| 4 · Revision | [Revisions across linked parts](#revisions-across-linked-parts): keep copies, exceptions, abutments and joints of paths. | Build the crossing on the original ground and revise it under trial conditions. |
| 5 · Access | [Access and buildability](#access-and-buildability): street and rooms separately, with the obstacle marked. | Walk the routes and check neighbor updates, water, rails and redstone in the game. |

### Safe site changes

- Follow the installed objects of an approved design through new surveys, also when a survey gives them new UUIDs. Show old and new position, direction, text, equipment and contents. Ask when a match is unclear and never remove objects that do not belong to the design.
- Give every removal or replacement its own action. If a file format cannot express it, show a task with the place and the correction. Keep it open until a new survey confirms the result. A repair by hand in another editor still counts as a failure of the workflow.
- Check the whole site before and after every change, including the support of blocks and objects outside the selection. Show the detail that would fall and the edit that causes it.

**Acceptance.** Install a “Market” display and accept the survey as the baseline. From that baseline, delete the display, rename it to “Bakery” and move it two blocks, in three separate runs. Replay each change through Axiom and Litematica on separate disposable copies. After the deletion no display is left. After the others there is exactly one, with the right text and place. A display that is unchanged or doubled must prevent the sign-off. A second survey asks for no more work, and other objects are untouched.

**Protection test.** Protect a standing oak sign, a rail, redstone wire, a white carpet and a lantern, one at a time. Refuse to dig away the stone below. Notice when the wall behind a protected item frame is removed. Allow the flower pot where Java 26.3 allows it. Check at the edit and again in the exported changes.

### Client and crew handoff

- Show signs, banners, dressed stands and displays at their real size and direction in the view and in the clean picture. Use the chosen resource pack, show day and night, and say what is only approximate before the approval. Edit paintings, item frames, poses and formatted signs.
- Give objects, texts, equipment and chest contents to crews together with the blocks. List them separately, so nothing is counted twice. Mark tasks that nobody has or that two crews have.

**Acceptance.** In the Furnished Shop, removing any visible object changes the clean picture, and the approved view shows every detail. Account for 68 blocks, eight objects, 20 furnishing tasks, 24 stocked diamonds and two helmets. Leave out one furnishing on purpose and catch it before printing. Then furnish the [empty shop](trials/shop.strata), change the timber, turn a section and copy it. A second builder opens the approval on another computer, installs from the package and checks the result with the target pack by day and night. Issue one change after the installation, with the site checks above.

### Direct editing on surveyed sites

- Use the visible site plus the design for snapping, for the space of objects and for lighting. Select and change details directly in the view. Keep the panel open along a row of signs or chests and show exactly which values changed.
- Group large changes by area and kind, and let builders look at every place on the model.
- During a drag, check only the sections, neighbors and objects it touches. Before delivery, check everything and compare the two results.

**Acceptance.** Select the floor of the shop at (2, 60, 2). A stand appears at Y = 61. With only the stand added and nothing selected, lighting finds the same 181 floor cells as with the floor selected. Change a chest of the site from four diamonds to eight, confirm once, then pave elsewhere without being asked about the chest again.

**Speed target.** One edit on a survey of 8,388,608 blocks takes less than 16 ms. [Met](#speed-on-large-sites).

### Revisions across linked parts

- Select the same region in linked copies, see what changes and keep exceptions. Show links that would break before anything is applied. Detaching stays a choice.
- Offer a number of bays and fixed abutments for bridges. Path ends stay linked when the grade changes, and broken joints are shown first.

**Acceptance.** Widen only the road of [Suncrest Viaduct](examples/Suncrest%20Viaduct.strata) by two blocks. Keep the gate, the piers and the ten linked copies. Make the [Gabled Cottage](examples/Gabled%20Cottage.strata) eight blocks longer along Z and keep its eight roof links. Confirm both after undo, redo, reopening and export. On the [terraced courtyard](trials/courtyard.strata), widen matching windows by one and raise the approach by two. Keep the special corner, the monument and all landings usable.

### Access and buildability

Report the way outside and the way inside separately. Draw the route from the street to the goal and mark the first obstacle. The builder says whether doors can open and ladders count. Mark uncertain steps over partial blocks.

**Acceptance.** On the [waterfront](trials/waterfront.strata), check the way through the front door of A1 and up its ladder. Protect barrels at (5, 1, 6) and (5, 2, 6) just inside. The street stays clear, but the way inside must end at the barrels. Review all 40 entrances and 12 crossings. On a disposable target, walk the routes and check neighbor updates, water, rail junctions and redstone. Correct failures at their coordinates in Strata.

## Preview milestones

These ten milestones say what each step should give a builder and how it is tested. All of them are built as a preview. The release plan above comes first where a review found gaps.

| Milestone | What the builder gets |
| --- | --- |
| [1.2 · Trusted delivery](#12--trusted-delivery) | Know exactly what the recipient gets and catch losses before export. |
| [1.3 · Real sites](#13--real-sites) | Fit a design to surveyed ground and deliver only the agreed changes. |
| [1.4 · Advanced modeling](#14--advanced-modeling) | Revise complex shapes and repeated architecture across a site. |
| [1.5 · Professional detailing](#15--professional-detailing) | Furnish, light and finish a commission inside the editor. |
| [1.6 · Production workflow](#16--production-workflow) | Review revisions with a client and issue construction plans. |
| [1.7 · Intelligent architecture](#17--intelligent-architecture) | Resize a finished building and keep its proportions and details. |
| [1.8 · Procedural design](#18--procedural-design) | Turn a style built by hand into variations that can be edited. |
| [1.9 · Landscape and infrastructure](#19--landscape-and-infrastructure) | Redesign a district by changing ground, streets and connections. |
| [1.10 · Design intelligence](#110--design-intelligence) | Compare alternatives and merge the work of several builders. |
| [2.0 · The living project](#20--the-living-project) | Compare the design with the construction and issue only the remaining work. |

## Verification record

22 December 2026, on Windows 11.

- `cargo test --workspace` runs 899 tests. All passed. Five more tests are left out on purpose: they print times, draw pictures to look at, play a sound or run as long as you like.
- [State comparison](tests/check-states.sh) with Java 26.3: 35,708 block states and 1,282 plain blocks, turned and mirrored. No errors. 8,080 differences are deliberate: when a whole building is mirrored, corner stairs and double chests change sides, which the game does not always do for a single block.
- [Agent checks](README.md#run-the-tests) with Node.js: all passed. The [check with a real Codex](tests/check-agent-codex.js) was not run.
- 30 example and trial files went through all three file formats and came back the same.
- The program was killed 480 times while it wrote a project or a recovery copy. Nothing was lost. About 22,800 damaged files were opened without a crash.

These checks use files and builds in memory. They do not replace the game.

**Not checked again for this version**

- **The real mods.** Three Java checks give exported files to Axiom and Litematica and wait for an instance with both mods: [positions, states and support](tests/Interop.java), [placing on a site](tests/IntentPlacement.java) and [the furnished shop](tests/Shop.java). So far only Minecraft's own code has read furnishings that this version wrote, on 22 December: the shop from a Litematica export with its block displays, and every kind of sign, banner, frame, painting, pose and display that the panel can make.
- **Any delivery in the game**, by day or night, with or without a resource pack.
- **A second computer or a second builder**, for approvals, team folders and packages.
- **Times of real builders.** None have been collected.
- **The release tests of the ten milestones, by hand.** Automated tests cover many of their numbers, but nobody has gone through each test in the window from start to end.
- **Linux.**

| Priority | What tests show | What remains |
| --- | --- | --- |
| 1 · Installed objects | [Construction tests](crates/plan/tests/reconcile.rs): new UUIDs, two objects in one cell, other objects that stay, confirmations that hold for one survey only, repeated surveys. The Market display is deleted, renamed and moved, and both file formats return zero or exactly one. The [same in the editor](crates/app/tests/gui/planning.rs), with the corrected copy. | Pasting never deletes an object. Confirm the exact object and save a separate copy of the site. Never paste that copy over the installation. A new survey is needed before sign-off. |
| 1 · Protected support | [Site tests](crates/core/tests/site.rs) refuse to take the support from a sign, rail, wire, carpet, lantern, item frame or painting. The flower pot passes. Quick checks and full checks agree. | Paintings from mods count only their anchor cell. Neighbor updates need the game. |
| 2 · View and controls | [Picture tests](crates/picture/tests/furnish.rs): every object, text, pattern, pose and size changes the picture. [Detail tests](crates/app/tests/gui/details.rs) cover the panel, day and night, and resource packs. | An approval remembers the fingerprint of the pack. Share the pack yourself. Light, poses, special models, fonts and movement are approximate. The painting list has 1 × 1 paintings. |
| 2 · Delivery | [Phase tests](crates/plan/tests/phases.rs) and the [shop lesson](crates/app/tests/gui/guides.rs): 68 blocks, eight objects and 20 tasks for two crews. Missing and double claims stop the lists. The sign is renamed, a chest changed, the design approved, and sheets, lists and package are saved. | A second builder must rebuild it and check the installation. |
| 3 · Editing | The [stand at Y = 61, the 181 floor cells](crates/app/tests/gui/details.rs), dragging, undo and going from sign to sign. [One question](crates/core/tests/site.rs) for the chest of four diamonds, none for paving later. The review [frames each of its changes](crates/app/tests/gui/delivery.rs). | Whole sessions with real builders. |
| 4 · Linked parts | [Resize tests](crates/build/tests/resize.rs): the road goes from 11 to 13 with all ten links and the gate as it was. The cottage grows by eight and keeps its links. Four windows in four directions change together, and the monument stays. [Path tests](crates/build/tests/ground/paths.rs): twelve bays, fixed abutments, and an approach that stays walkable when it rises by two. | The examples use spans and directions that Strata supports. Look at every detached link before applying. |
| 5 · Routes | [District tests](crates/build/tests/ground/district.rs) check 40 buildings and 12 crossings. The [walk in house A1](crates/plan/tests/routes.rs) goes through the door and up the ladder, and stops at the barrels at (5, 1, 6). The same [in the editor](crates/app/tests/gui/delivery.rs). | A route is an estimate within a million cells. Walk uncertain steps in the game. |

More tests by subject:

- **Files.** [Formats](crates/core/tests/format.rs): separate regions, empty margins, clear cells, old projects, damaged files.
- **Everyday building.** [The README and tutorial, step by step](crates/app/tests/gui/guides.rs): 48 replacements in eight copies of the cottage roof, the viaduct with its own gate, the level Y = 6 of the mill.
- **Copies.** [A bridge over a path](crates/core/tests/site.rs) keeps four parts and ten copies and replaces only two site blocks. [Parts in the editor](crates/app/tests/gui/parts.rs).
- **Crews.** The [phase check](crates/plan/tests/phases.rs) finds 4,595 double claims in the viaduct and 3,877 gaps in the mill.
- **Style.** [Twenty different buildings](crates/build/tests/style.rs) follow a change of their kit, and work by hand stays.
- **Teams.** [Merging drafts through a shared folder](crates/plan/tests/team.rs).
- **Assist and agents.** [Requests and plans](crates/assist/tests/engine/orders.rs), [the open window](crates/assist/tests/live.rs), [Codex against a stand-in](crates/assist/tests/codex/main.rs). The [agent evaluation](AGENT_EVAL.md) says what agents have built. How good their designs are, how much people repair and whether time is saved still need [paired trials](trials/assist.html).

### Speed on large sites

On a survey of 8,388,608 blocks, checking an edit of one block took less than 0.1 ms. On the waterfront site with 113,149 blocks, a whole picture with a placed block took at most 2.2 ms of processor time. Very large edits over a survey stop the window for a moment: 53 ms for 1,000,000 blocks. [UX.md](UX.md#measured) has all numbers and how they were taken. The [speed example](crates/core/examples/speed.rs) repeats the survey measurement:

```sh
cargo run --release -p strata-core --example speed EMPTY_FOLDER
```

These times leave out the hand of the builder and the time to decide. They do not show that Strata is faster than Creative.

### Waterfront comparison

Keep the published brief and the test with one more landmark apart. The second protects andesite at (20, 0, −1) and so changes the foundation. Both keep the gatehouse.

| Case | Placed | Removed | Blocks at the end |
| --- | ---: | ---: | ---: |
| [Published brief](trials/scoring.js) and [start](trials/waterfront.strata) | 79,880 | 37,031 | 120,143 |
| One more landmark | 79,877 | 37,036 | 120,138 |

[Delivery tests](crates/plan/tests/delivery.rs) and [district tests](crates/build/tests/ground/district.rs) reach these numbers and find nothing in a protected cell. The published revision has 32,509 new grading cells and 23,376 new cells of earth material. These overlap, so never add them. The Java check of both packages waits for the mods. The time target for people is still open.

## Design principles

- **Keep the first block one click away.** People build freely and add links on the model when they help. Advanced controls stay optional.
- **Keep every result editable.** Builders can inspect, change or detach what Strata generates and go on block by block. Exports are ordinary Minecraft blocks and objects.
- **Keep the builder in control.** Show large changes on the model first, mark conflicts and protected details, ask before a suggestion is applied, and make everything undoable.
- **Check the result in Minecraft.** Correct block states matter more than a pretty preview. Say what is approximate and check it in the game.

## 1.2 · Trusted delivery

Compare not only blocks and states, but also covered regions, empty cells, block data and objects.

1. **Keep what empty cells mean.** Tell apart place, clear and leave untouched in import, editing, saving and export. Keep the borders of regions and margins that are empty on purpose. If a file format cannot express something, say before writing what gets lost and offer a safe way.
2. **Check what is exported.** While somebody edits a floor, count the blocks around it. For a selection that will stand alone, count only the cells it will contain. Report half doors and beds, missing supports, leaves that would decay and unknown block states. Lead the builder to each of them.
3. **Protect existing details.** Keep the text of signs, the contents of chests and other data during edits. Warn before an edit would leave an object without its support or throw data away. Offer to skip or cancel until the editor can do it safely.

**Needed by later milestones.** Parts have fixed identifiers, pivots and coordinates of their own. These and the placement instructions survive saving, reopening and undo.

**Release tests**

- Send two pier regions at X = 0–2 and 10–12 through export and import. Stone stays at 1 and 11, only 0, 2, 10 and 12 are cleared, and the seven cells between them at 3–9 stay untouched. Check the result on a disposable copy of a site.
- In [Gabled Cottage](examples/Gabled%20Cottage.strata), export only the upper half of the door at (0, 2, 4). Then, separately, remove the floor below the door at (0, 0, 4). Catch both problems before delivery. Report a hedge of ordinary leaves that stands alone and would decay.
- Change an oak sign that says “West gate” to spruce and move its furnished room ten blocks. After reopening, the text and the places of the objects are right. If not, stop the edit before it changes the project.

## 1.3 · Real sites

- Load a survey of the ground that cannot be edited, with its world coordinates, direction and protected areas. Keep the design apart from the ground.
- Show what is added, replaced, dug out and filled. Check supports against the site with the design on it. Export only the changes, with a material estimate.
- Insert whole projects with parts and links that can still be edited, besides pasting plain blocks.

**Needed by later milestones.** Survey and design are separate layers. Every module remembers its position, turn and mirroring.

**Release test.** On a flat dirt site at Y = 60, add a strip of dirt from (25, 61, 6) to (35, 61, 6). Place the lowest corner of [Suncrest Viaduct](examples/Suncrest%20Viaduct.strata) at (0, 61, 0). Keep all four named parts and ten linked copies. Find the two overlaps before placing, and leave the nine dirt blocks that stay inside the bridge out of the estimate. Reopen, revise and compare every exported change with the survey. No protected cell may change.

## 1.4 · Advanced modeling

- Draw cross-sections that can be edited later, and pull them along paths for arches, ridges, curved ramps and diagonal walls. Shape the ground and show collisions before anything is applied.
- Keep turns, mirroring and attached data when a module is copied or imported. The same rules hold for linked and radial copies. Show the changes for each copy and keep exceptions that were made on purpose.

**Needed by later milestones.** Paths, sizes, links and exceptions are saved, so that the original shape can be changed after it was placed.

**Release test.** Build a sloping courtyard in the editor with four wings in four directions, one special corner and a curved approach. Widen the windows once and raise the road. Check all directions, the special corner and the protected ground after undo, redo and reopening. Rebuild the roof and the landscape of the mill in the editor and count the corrections by hand.

## 1.5 · Professional detailing

Edit signs, banners, filled chests, armor stands, displays and furniture directly, with a preview. Move, turn and copy them together with their rooms. Show how light spreads and say which effects have to be checked in the game.

**Needed by later milestones.** Blocks, block data and objects belong to a part in the same way, and keep their support and direction in edits and exports.

**Release test.** Furnish a shop from an empty room, change the timber, turn the room and copy it. Check texts, patterns, contents, supports, directions and the number of objects independently in the exports for both mods. Check light and the look of the resource pack in the game. Make all corrections in Strata.

## 1.6 · Production workflow

- Save revisions that can be restored, approved views, comments and project palettes. Compare the design with the approved revision.
- Build in ordered phases that do not depend on overlapping parts. Track progress, balance the lists of the crews and print labeled plans across several sheets.

**Needed by later milestones.** Every part, phase and drawing records the revision it belongs to. Changes are tracked from the last approved version.

**Release test.** Open an approved project on a second computer and get the same views. Issue a revision and divide the work between two crews. Every block belongs to exactly one of them. Starting from the parts as they are, find the 4,595 double claims of the viaduct and the 3,877 unassigned cells of the mill. The totals of the crews match the project. Print a span of 256 blocks on sheets that can be read.

## 1.7 · Intelligent architecture

Select a finished wall, mark the corners to keep, choose a window bay to repeat and drag the end of the wall. The new number of bays, the spacing, the roof and the difference in material show while the handle moves.

- Mark in the view what is fixed, repeated or stretched. Divide leftover space in whole blocks.
- Put parts into parts and link sizes across walls, floors, foundations and roofs. Drag a ridge to change the slope of a roof and keep its overhang.
- Keep interiors and work done by hand. Show where a new size would break a link, and let the builder solve it, detach the detail or go back.

**Release test.** Widen a furnished cottage from 11 to 19 blocks and extend a railway station from three bays to twelve. Keep the entrance, staircase, furniture, end bays and overhangs. Undo, redo and reopen both. Check the exported sizes and the difference in material, and count repairs by hand.

## 1.8 · Procedural design

Put together a style from your own windows, wall panels, supports, roofs and palettes. Draw a footprint, try variations and finish the chosen one by hand.

- Offer adjustable roofs, straight and spiral stairs, arches, domes, vaults and façades.
- Weather walls by height, exposure and nearby materials. Make trees, plants and rocks with the same tools.
- Offer an optional visual editor for rules. Save the rules, the seed and the chosen variations, so that a change in one place leaves the rest alone.

**Release test.** Make twenty different village buildings from one kit. Change the shared roof trim and rebuild the buildings it touches. Every linked roof follows, a detached shopfront stays as it is, and reopening gives the same blocks again.

## 1.9 · Landscape and infrastructure

Change the cross-section of a street and see what it does to bridges, retaining walls, foundations and entrances before accepting it.

- Raise, smooth, flatten and terrace the ground. Shape mountains, valleys, rivers and coasts with layers of soil and plants that fit the biome. Count digging and filling again whenever the ground changes.
- Draw connected roads, crossings, railways, bridges, tunnels, canals and aqueducts. Change slopes and cross-sections. Mark places that are too low or where water runs out.
- Set plots, districts, distances from the street, height limits and protected landmarks. Buildings can follow a street, and foundations can follow the ground.

**Release test.** Lay out a waterfront on a hillside with forty buildings. Raise the quay by three blocks and widen the main street. Look at every entrance, crossing and foundation it touches. Check headroom and earthwork, keep the historic gatehouse and confirm that no protected cell changed.

## 1.10 · Design intelligence

Try alternatives, weigh them against each other and combine the work of several builders without losing the approved design.

- Compare alternatives under clear conditions: 30% lower material cost with your own prices, one more floor on the same footprint, or three roof shapes. Show which conditions each one meets and what is missing.
- Check headroom, routes, stairs, rooms, light, materials and how hard it is to build. Show repetition and let the builder decide where variety helps.
- Offer AI suggestions as an option and only as proposals that can be edited. Show what they change before the builder accepts them.
- Let several builders work at the same time or on separate branches. Compare in the view, solve conflicts and share parts. Clients can pin comments to the model.

**Release test.** Two builders revise separate wings of a castle and change the shared gate in different ways. Compare the alternatives, solve the conflict at the gate and get the merged revision approved. The work of both stays, comments stay in place, and no rejected suggestion reaches the export.

## 2.0 · The living project

Keep survey, design, approved revisions, phases and upkeep in one project. Load a new survey of the world and compare it with the last agreed one and with the design.

| In **Construction progress…** | Meaning | What the builder does |
| --- | --- | --- |
| Green · Complete | The site has the approved blocks and the right number of objects, in the right places and with the right details. | Confirm it with the latest survey, removals too. |
| Blue · Outstanding | The design changed and the site is still as in the last survey. | Put it into the next work package. |
| Yellow · Different | Something planned is there with another material, state or detail. | Look at the difference. Accept it or schedule a repair. Repairs that no file can express stay visible. |
| Red · Conflict | Two changes want the same place, something finished is missing, or a protected area changed. | Decide before the work there is issued. |
| Purple · New on site | Something was built that is not in the plan. | Take it into the design or keep it as part of the site. |

Every color also has a word and a symbol. A conflict comes before all others: another roof tile is a difference, but a new wall in front of a planned entrance is a conflict. Unsolved conflicts stay out of work packages. Changes that are taken over become a new revision, and only the remaining drawings, lists and files are made again.

**Release test.** Load a half-built survival base with finished rooms, an unfinished wing, a façade in another material, a support that is missing again and an extension that players built. Check the places and numbers of all five states. Take over the extension, accept the façade and schedule the repair. Apply the approved package to a disposable copy and survey it again. Nothing is outstanding, nothing is doubled and nothing else changed. The old surveys and the approved design stay as they were. Repeat the [Market display test](#safe-site-changes) before accepting the baseline.

## How we will measure success

Use the [trial protocol](trials/PROTOCOL.md), the [offline timer](trials/START.html) and the [scoring rules](trials/scoring.js). Compare Strata with the usual Creative setup of each builder. Record attempts that got stuck, and leave blank what was not measured.

- **Four paired briefs.** Start the cottage, the terraced courtyard, the occupied crossing and the furnished shop from equal sites. Show the revision only after the draft. For the [bridge](trials/bridge.strata), build twelve bays over 156 blocks on the surveyed ground, widen the walkway by two and change the material of the piers. Keep the gate and the protected strip. Inserting a finished viaduct only tests the file exchange.
- **Method.** Builder, computer, Java version, resource pack and brief are the same in a pair. Do every brief in both orders of the tools. Use the tools in the window, without prepared or recorded solutions and without scripts. A run that got stuck, a missing partner or a missing check prevents a pass.
- **Measures.** Time planning, drafting, revision, transfer, verification and repair separately, without waiting for the client. Note every switch to another program and why. The counter of Creative edits misses work in other editors, so read these notes as well. Capturing the site, the controlled placement and the independent check are allowed.
- **Pass for a brief.** The median of the whole delivery and the median of the revision must both be shorter in Strata. Every Strata run needs an independent check, no building or repair in Creative, no unintended change, not even a repaired one, and no more final errors than its Creative partner.

**Separate checks.** Get the same client view on a second computer. Check the change to the furnished shop, the protected supports and the routes on disposable copies. Check liquids, rails, redstone and neighbor updates in the game. Keep the evidence with the approved design. A good time alone does not settle any of these.

**Waterfront target · Open.** Run the [published case](#waterfront-comparison) separately in Strata. Raise the quay by three blocks, widen the main street from five to nine, go from two floors to three and change the spruce roofs to brick. Keep the gatehouse and look at all 40 entrances and 12 crossings. **Revision, transfer and repair must take less than 1,200 seconds together**, with conflicts and export. Record waiting for the client and the independent check separately. The run must be finished and checked, without final errors, unintended changes or Creative edits. Report how many of all attempts passed.
