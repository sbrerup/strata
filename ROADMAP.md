# Strata roadmap · From 2.0 preview to production

**Goal** — A professional builder can design, revise and deliver a Minecraft Java commission in Strata faster than in their usual Creative workflow, with **zero trips into Creative to author or repair the build**.

Strata includes a [first-person Play mode](README.md#play-in-first-person) for building and checking movement in the open project. Builders can use external tools for read-only site capture, controlled placement and final verification in the target game. Full survival simulation and live world writes stay outside Strata.

**Release decision · 18 December 2026** — Keep 2.0 in preview. All five engineering priorities have implementations and automated checks. The two release blockers now have regression coverage. Before shipping, verify the handoff on another machine and test delivery in Minecraft. Paired builder sessions will determine whether Strata saves time. The last shipped release is 1.1.

## Release plan

Start with the [Furnished Shop example](examples/Furnished%20Shop.strata) to review the two crews and approved design. Use the [empty shop](trials/shop.strata) for the actual trial. The [verification record](#verification-record) separates the automated evidence from the [field trials](#how-we-will-measure-success).

| Priority | Implemented in the preview | Remaining field check |
| --- | --- | --- |
| 1 · Release blocker | [Safe site changes](#safe-site-changes) track installed objects, produce a corrected site copy and protect neighboring supports. | Verify the replacement workflow on a disposable installation and independently survey it. |
| 2 · Release blocker | [Client and crew handoff](#client-and-crew-handoff) includes furnished day and night views, pack checks and crew sheets. | Have a second builder reproduce the room from the issued package and compare both views in the target pack. |
| 3 · Editing | [Direct editing on surveyed sites](#direct-editing-on-surveyed-sites) includes viewport selection, drag, field changes and grouped review. | Measure complete authoring and revision sessions. |
| 4 · Revision | [Revisions across linked parts](#revisions-across-linked-parts) preserve copies, overrides, abutments and route joints in the tested scenarios. | Build the occupied crossing from the original terrain and revise it under trial conditions. |
| 5 · Access | [Access and buildability](#access-and-buildability) separates street clearance from interior routes and highlights obstructions. | Walk routes and verify neighbor updates, water, rails and redstone in game. |

### Safe site changes

- Track which installed objects belong to an approved design across fresh surveys, including surveys that assign new UUIDs. Show old and proposed position, orientation, text, equipment and contents. Require confirmation for ambiguous matches and never remove unrelated site objects.
- Give each removal or replacement an explicit action. If a format cannot express it, show a blocking task with the location and required correction. Keep the issue open until a fresh survey confirms the result. A manual repair in another editor still counts as a workflow failure.
- Validate the combined site before and after each change. Include supports for retained blocks and attached objects outside the selection. Highlight both the invalidated detail and the edit that caused it.

**Acceptance** — Install a “Market” display and accept the survey as the baseline. From that same baseline, try deleting the display, renaming it to “Bakery” and moving it two blocks in three separate runs. Replay each change through both Axiom and Litematica on separate disposable copies. The deletion must leave no display. The other runs must each leave exactly one with the correct text and position. An unchanged or duplicate display must prevent sign-off. Verify a second survey produces no repeat work and leaves unrelated objects untouched.

**Protection test** — Protect a standing oak sign, rail, redstone wire, white carpet and lantern in separate cases. Refuse excavation of the supporting stone. Catch removal of the backing behind a protected item frame. Allow the flower pot case where Java 26.3 permits it. Repeat the checks at edit time and on the exported changes.

### Client and crew handoff

- Render signs, banner patterns, equipped stands and displays at their actual scale and orientation in the viewport and clean PNG. Support the chosen resource pack, preview day and night, and flag approximations before approval. Add controls for paintings, item frames, stand poses and formatted signs.
- Assign object placement, text, equipment and container stock to crews alongside the block plan. List these separately so the crew can reconcile materials without double counting. Flag unassigned and duplicate tasks.

**Acceptance** — In the [furnished shop test](tests/detailpanel.cpp), verify that removing visible objects changes the clean image and that the approved view shows each detail. Account for 66 blocks, eight objects, 24 stocked diamonds and two helmets. Deliberately omit one furnishing assignment and catch it before printing. Then furnish the [empty shop](trials/shop.strata), change the timber, rotate and duplicate a section. Have a second builder reopen the approval on another machine, install from the package and verify the result in the target pack by day and night. Issue one change after installation using the site checks above.

### Direct editing on surveyed sites

- Use the visible survey plus the proposal for snapping, object footprints and lighting scope. Allow builders to select and adjust details directly in the viewport. Keep the inspector open across a row of signs or cabinets and show exactly which values changed.
- Group large changes by area and operation. Let builders inspect every affected location on the model. The Waterfront brief affected 72,886 existing cells, but the [confirmation dialog](src/site.cpp) listed only the first 128.
- Check only the affected sections, dependent neighbors and objects during a stroke. Run the full audit before delivery and compare the results with the incremental checks.

**Acceptance** — Select the Shop floor at (2, 60, 2). A stand should preview at Y = 61. With only the stand added and no selection, lighting should find the same 181 eligible floor cells as an explicit floor selection. Change a surveyed chest from four diamonds to eight, confirm once, then pave elsewhere with no repeated chest prompt.

**Commit target met** — The median was below 16 ms on the 8,388,608-block survey. See [survey performance](#survey-performance) for the protocol and separate viewport timings.

### Revisions across linked parts

- Let builders select the same subregion across linked copies, preview the affected geometry and preserve local overrides. Show any links that would break before committing. Keep detachment optional.
- Offer bay count and fixed abutments for bridges. Let path endpoints stay linked through grade edits and highlight disconnected joints before applying changes.

**Acceptance** — Widen only the road on [Suncrest Viaduct](examples/Suncrest%20Viaduct.strata) by two blocks. Preserve the gate, piers and ten linked copies. Extend the [bundled cottage](examples/Gabled%20Cottage.strata) by eight along Z and retain its eight existing roof links. Confirm both edits after undo, redo, reopening and export. On the [terraced courtyard](trials/courtyard.strata), widen matching windows by one and raise the approach by two. Preserve the custom corner, monument and all usable landings.

### Access and buildability

Report exterior clearance and interior reachability separately. Draw the route from street to destination, highlight the first obstruction and let the builder specify whether doors can open and ladders count. Mark uncertain movement through partial blocks for inspection.

**Acceptance** — On [Waterfront](trials/waterfront.strata), check the route through A1’s front door and up its ladder. Protect barrels at (5, 1, 6) and (5, 2, 6) just inside the entrance. The approach remains clear, but the interior route must fail at the barrels. Review all 40 entrances and 12 crossings. On a disposable target, independently walk the routes and check neighbor updates, water containment, rail junctions and redstone where present. Return failures to their coordinates in Strata for correction.

## Preview milestones

These ten milestones describe the intended capabilities and their original release tests. Preview status means some functionality is available. The release plan above takes priority where the review exposed gaps.

| Release | Status | Builder outcome |
| --- | --- | --- |
| 1.2 · Trusted delivery | Preview | Know exactly what the recipient will get and catch losses before export. |
| 1.3 · Real sites | Preview | Fit a design to surveyed terrain and deliver only the agreed changes. |
| 1.4 · Advanced modeling | Preview | Revise complex shapes and repeated architecture across a whole site. |
| 1.5 · Professional detailing | Preview | Furnish, light and finish a commission inside the editor. |
| 1.6 · Production workflow | Preview | Review revisions with a client and issue coordinated construction plans. |
| 1.7 · Intelligent architecture | Preview | Resize a finished building while preserving its proportions and details. |
| 1.8 · Procedural design | Preview | Turn a hand-built architectural style into reusable, editable variations. |
| 1.9 · Landscape and infrastructure | Preview | Redesign a district by adjusting terrain, streets and connections. |
| 1.10 · Design intelligence | Preview | Compare alternatives and merge contributions from multiple builders. |
| 2.0 · The living project | Preview | Reconcile the design with construction and issue only the remaining work. |

## Verification record

18 December 2026

The professional review found two release blockers. A moved display could leave a duplicate behind after sign-off, and the clean shop image could omit all eight objects. The checks below exercise both failures in the current preview. All nine CTest suites, the OpenGL checks and the local Java 26.3 reader and state comparisons passed. These checks use files and in-memory placements. **Real builder times, second-machine acceptance and in-game verification remain open.**

**[Strata Assist](ASSIST.md) · Preview** — Desktop, offline commands, file CLI and [live and file MCP sessions](MCP.md) share proposal checks. The [revision fixtures](tests/assisttrials.js) verify 54 cottage replacements, a 13,916-block viaduct and a 120,143-block Waterfront. The Java readers agree on all 3,903 castle positions and block states. The [Codex flow](tests/assistcodex.cpp) covers sign-in, account changes, consent, geometry queries, draft repair, refinement and undo with a simulated app server. The [custom endpoint tests](tests/assistplanner.cpp) also simulate the provider.

**[Agent evaluation](AGENT_EVAL.md)** — An evaluator revised the roof, designed Four Lanterns Court and changed the sails in a Litematica import. An installed Codex client called all nine compact file tools. In the scripted revision replay, short indexes and combined checks reduced tool response text by 82–87% compared with the earlier workflow. Live model quality, human repair effort and end-to-end time savings still need [paired builder trials](trials/assist.html).

| Priority | Verified behavior | Scope and remaining risk |
| --- | --- | --- |
| 1 · Installed objects | [Construction tests](tests/reconcile.cpp) cover changed UUIDs, co-located objects, unrelated neighbors, stale confirmations, duplicate counts and return surveys. [Both readers](tests/IntentPlacement.java) found zero Market displays after deletion and exactly one correct display after renaming or moving it. | A normal additive paste cannot delete an existing object. Confirm the exact removal or replacement and save a separate complete site copy. Never paste the copy over the installation. A fresh survey is required before sign-off. |
| 1 · Protected supports | [Edit and export checks](tests/planning.cpp) and [site tests](tests/site.cpp) reject removing support for a sign, rail, wire, carpet, lantern or backed frame. The pot exception passes. The [Java static check](tests/Interop.java) independently confirms the six block cases. | Java placement rules cover supported vanilla states. Unknown painting variants use the anchor cell. Test neighbor updates in the target game. |
| 2 · View and controls | [OpenGL captures](tests/gui.cpp) detect the removal of each of eight objects and changes to lettering, patterns, equipment, transforms, lighting and pack textures. [Java checks](tests/Shop.java) read formatted signs, two wall frames and a painting from both exports. | Client previews record the pack fingerprint. Share the pack separately. Light, poses, special models, fonts and animation remain approximations. The painting picker offers supported 1 × 1 variants. |
| 2 · Delivery | The [shop checks](tests/detailpanel.cpp) reconcile 66 blocks, 20 furnishing tasks, eight objects, 24 diamonds and two helmets. Missing and duplicate claims block unapproved delivery. The separate [empty shop](trials/shop.strata) replay changes the timber, rotates and copies a bay, adds two lanterns, reopens approval and applies 68 blocks to the unchanged 404-block shell. After the Bakery correction both formats return 472 blocks, eight objects and zero outstanding work. | The automated replay uses a scripted design. A second builder must still reproduce it and verify an installation independently. |
| 3 · Editing | [Inspector](tests/inspector.cpp) places a stand at Y = 61 over the selected floor, finds all 181 eligible floor cells, drags and undoes the stand and advances through signs. [Site review](tests/site.cpp) changes four diamonds to eight with one confirmation, then paves nearby. The review can frame the last of 400 edits and filter them by operation and section. | A stroke checks affected sections and dependencies. A separate full audit checks delivery. See the [measurements](#survey-performance). |
| 4 · Linked construction | [Architecture](tests/architecture.cpp) widens the Suncrest road from 11 to 13 with all ten links and the independent gate intact. Extending the cottage by eight retains eight existing links and adds eight. On the courtyard, four oriented windows widen and the approach rises by two. A route connects both landings with the corner and monument intact. Tests include undo, redo, reopening and both exports. [Path checks](tests/modeling.cpp) cover twelve bays and fixed abutments. | The examples use supported spans and axes. Review any detached relationship before applying. Road stairs follow the centerline. |
| 5 · Routes | [Waterfront](tests/district.cpp) checks 40 buildings and 12 crossings in both variants. [Access tests](tests/alternatives.cpp) reach the A1 upper landing via the door and ladder. The two barrels preserve street clearance and stop the interior route at (5, 1, 6). Door and ladder options, partial-block markers and model tracing are exercised. | Static routing estimates movement within a million-cell region. Walk uncertain steps and verify the site in the target runtime. |

The [state comparison](tests/check-states.sh) covered 35,708 Java 26.3 states and 1,282 bare block IDs with zero unexpected errors. It reports 8,080 known geometric mirror exceptions for differences between individual block state and whole-assembly reflection.

**Earlier regression coverage** — [Coordinate paste](tests/paste.cpp) retains four viaduct parts and ten copies while leaving nine raised dirt cells alone. The [mill replay](tests/rebuild.cpp) reproduces the roof and grounds with 135 and 2,656 box commands, including 92 and 1,550 individual blocks. The [phase audit](tests/phases.cpp) detects 4,595 duplicate claims and 3,877 gaps and prints eight sheets for a 256-block span. [Style revisions](tests/style.cpp) exercise ten generators and twenty varied buildings. [Team review](tests/team.cpp) covers explicit merging of shared-folder drafts. Captured façade panels remain one block deep. Compare alternatives retains its offline JSON exchange.

### Survey performance

The [commit benchmark](tests/site.cpp) makes three warm-up edits and 35 measured single-block edits above the terrain. Each timed interval covers starting the edit, placing a block and finishing the edit. The full audit runs afterwards and agreed on every edit. The [graphics benchmark](tests/gui.cpp) separately measures locating the hovered cell and rendering a clean frame with GPU readback in a 1,520 × 970 window. See [reproduction commands](README.md#build-and-verification).

| Survey | Review commit | Current median commit | Median pick and hover | Median render and readback |
| --- | ---: | ---: | ---: | ---: |
| 8,388,608 blocks | 71.6 ms | 0.168 ms | 0.034 ms | 2.929 ms |
| Waterfront | 4.1 ms | 0.126 ms | 0.007 ms | 1.663 ms |

These are separate local Release measurements. They exclude physical input latency and human decision time. They do not establish a speed advantage over Creative.

### Waterfront comparison

Keep the published brief and the extra landmark test as separate cases. The [district test](tests/district.cpp) protects andesite at (20, 0, −1) after saving the starter. The [Java verifier](tests/IntentPlacement.java) rejects changes at that coordinate only in the extra landmark case. The extra protection changes the foundation. Both cases preserve the gatehouse.

| Case | Placements | Removals | Final blocks |
| --- | ---: | ---: | ---: |
| [Published brief](trials/scoring.js) and [starter](trials/waterfront.strata) · both mod readers | 79,880 | 37,031 | 120,143 |
| Extra landmark · independently replayed through both mod readers | 79,877 | 37,036 | 120,138 |

**Two independent comparisons** — Each case starts from its own original and checks the applied changes against its approved design, protected cells and fresh survey. Both replays finished with zero outstanding work. The published revision has 32,509 [new grading cells](src/district.cpp) and 23,376 [new earth-material cells](src/site.cpp). The categories overlap. Never add them together. The human time target remains open.

## Design principles

- **Keep the first block one click away.** Let people build freely and add relationships directly on the model when useful. Advanced controls stay optional.
- **Keep every result editable.** Let builders inspect, override or detach generated geometry and continue editing individual blocks. Export ordinary Minecraft blocks and supported object data.
- **Keep the builder in control.** Preview significant edits in context, highlight conflicts and protected details, require approval for suggested changes and support undo.
- **Verify the result in Minecraft.** Favor correct block states and placement over a convincing preview. Identify approximations and check game-dependent behavior in the target runtime.

## 1.2 · Trusted delivery

Start by turning the review failures into regression tests. Compare region coverage, empty cells, block data and entities alongside occupied block positions and states.

1. **Preserve placement intent.** Distinguish place, clear and leave untouched through import, editing, native save and export. Preserve region boundaries and intentional empty margins. If a target format cannot express the requested operation, explain the loss and offer a safe alternative before writing.
2. **Check the exported scope.** Keep contextual checks for editing a floor. Independently validate a standalone selection using only the cells it will contain. Flag incomplete pairs, missing supports, decay-prone landscaping and unverified target states. Let builders locate and correct each finding.
3. **Protect existing detail.** Preserve compatible sign text, container contents and attached data during edits. Warn before an operation would strand an entity or discard unsupported data. Offer skip or cancel until the editor can handle that operation safely.

**Foundation for later releases** — Give parts stable identifiers, explicit pivots and local coordinates. Preserve those identities and placement instructions across native saves, reopening and undo.

**Release tests**

- Round-trip two pier regions at X = 0–2 and 10–12. Keep stone at 1 and 11, clear only 0, 2, 10 and 12, and leave the seven crossing cells at 3–9 untouched. Verify the result against a disposable site copy.
- In [Gabled Cottage](examples/Gabled%20Cottage.strata), export only the upper door cell at (0, 2, 4), then separately remove its floor support at (0, 0, 4). Catch both problems before delivery. Flag an isolated hedge of ordinary, nonpersistent leaves.
- Change an oak sign reading “West gate” to spruce and move its furnished room ten blocks. Verify the text and entity positions after reopening, or stop the unsupported edit before it changes the project.

## 1.3 · Real sites

- Import a read-only terrain survey with a world anchor, orientation and protected areas. Keep the proposed build separate from existing terrain.
- Preview additions, overwrites, excavation and fill. Check support against the site plus the proposed edits. Generate a change-only export and material estimate.
- Offer native project insertion with editable parts and links alongside the existing plain-block paste.

**Foundation for later releases** — Store the survey and proposed build in separate layers. Record each module's position, rotation and reflection relative to the project anchor.

**Release test** — On a flat dirt site at Y = 60, add a strip of dirt from (25, 61, 6) to (35, 61, 6). Place the minimum corner of [Suncrest Viaduct](examples/Suncrest%20Viaduct.strata) at (0, 61, 0). Retain all four named parts and ten linked copies. Identify the two overlaps before placement and exclude the nine unchanged dirt blocks inside the bridge bounds from the build estimate. Reopen, revise and verify every exported change against the survey. No protected cell may change.

## 1.4 · Advanced modeling

- Draw editable profiles and extrude them along paths for arches, ridges, curved ramps and diagonal walls. Add terrain grading and shaping tools with collision previews.
- Preserve rotation, reflection and attached data when copying or importing a module. Apply those same rules to linked instances and radial arrangements. Show proposed changes per copy and retain deliberate exceptions.

**Foundation for later releases** — Save editable paths, dimensions, component relationships and local overrides so a builder can revise the original shape after placing it.

**Release test** — Build a sloping courtyard through the editor with four differently oriented wings, a custom corner and a curved approach. Widen the windows once and raise the road. Verify all orientations, the custom corner and protected grade after undo, redo and reopening. Rebuild the mill’s roof and landscape through the UI and record manual corrections.

## 1.5 · Professional detailing

Add direct editing and previews for signs, banners, stocked containers, armor stands, displays and furniture. Move, rotate and duplicate them with their rooms. Provide lighting analysis and identify effects that need a target-runtime check.

**Foundation for later releases** — Give blocks, block entities and free entities a shared way to belong to a component. Keep their attachment points and orientation together through edits and exports.

**Release test** — Furnish a shop from a blank interior, change the timber, rotate the room and duplicate it. Independently verify text, patterns, inventories, attachment points, facing and entity counts in both supported mod exports. Check lighting and resource-pack appearance in the target runtime. Make all corrections in Strata.

## 1.6 · Production workflow

- Save recoverable revision checkpoints, approval views, annotations and project palettes. Compare the current design with the approved revision.
- Introduce ordered construction phases independent of overlapping part bookmarks. Track progress, reconcile crew inventories and export tiled, labeled plan sets.

**Foundation for later releases** — Record which design revision each component, phase and drawing depends on. Track changes from the last approved version so later releases can compare branches and reconcile site snapshots.

**Release test** — Reopen an approved project on a second machine and reproduce the client views. Issue a revision and divide construction between two crews. Assign each permanent block exactly once. Detect the viaduct’s 4,595 duplicate assignments and the mill’s 3,877 unassigned cells when using their current parts as a starting point. Reconcile crew totals with the project and print a 256-block span across readable sheets.

## 1.7 · Intelligent architecture

Let a builder select a finished wall, mark the corners to keep, choose a window bay to repeat and drag the end of the wall. Preview the new bay count, spacing, roof outline and material difference as the handle moves.

- Mark regions as fixed, repeatable or stretchable directly in the viewport. Balance leftover space in whole blocks.
- Nest components and link dimensions across walls, floors, foundations and roofs. Drag a roof ridge to change pitch while preserving the overhang.
- Preserve custom interiors and local overrides. Show where a requested size would break a relationship and let the builder resolve it, detach the detail or revert the change.

**Release test** — Widen a furnished cottage from 11 to 19 blocks and extend a railway station from three bays to twelve. Preserve the entrance, staircase, furnishings, end bays and roof overhangs. Undo, redo and reopen both projects. Verify the exported dimensions and material differences, and count manual repairs.

## 1.8 · Procedural design

Let builders assemble a style library from their own windows, wall sections, supports, roofs and palettes. Draw a footprint, explore variations and refine the chosen result by hand.

- Provide adjustable roofs, straight and spiral staircases, arches, domes, vaults and modular façades.
- Add weathering based on height, exposure and nearby materials. Let builders compose trees, vegetation and rock formations with the same tools.
- Offer an optional visual rule editor. Save the rules, seed and chosen variations so changing one part of a design leaves unrelated details intact.

**Release test** — Create twenty distinct village buildings from one kit. Change the shared roof trim and regenerate the affected buildings. Verify that every linked roof updates, a detached shopfront stays intact and reopening reproduces the same block layout.

## 1.9 · Landscape and infrastructure

Let builders edit a street profile and preview the effects on bridges, retaining walls, foundations and entrances before accepting the change.

- Sculpt, smooth, flatten and terrace proposed terrain. Shape mountains, valleys, rivers and coastlines with geological layers and biome-aware planting. Recalculate excavation and fill as the grade changes.
- Draw connected roads, intersections, railways, bridges, tunnels, canals and aqueducts. Edit gradients and cross-sections, and flag clearance or drainage problems.
- Define plots, districts, setbacks, height limits and protected landmarks. Allow buildings to follow a street alignment or adapt their foundations to the grade.

**Release test** — Lay out a hillside waterfront with forty buildings. Raise the quay three blocks and widen the main street. Preview every affected entrance, crossing and foundation. Verify the revised clearances and earthwork totals, preserve the historic gatehouse and confirm that protected cells are unchanged.

## 1.10 · Design intelligence

Give builders a way to explore alternatives, judge trade-offs and combine work without losing the approved design.

- Compare alternatives under explicit constraints. Try a 30% reduction in material cost using builder-defined prices, add a floor within the footprint or compare three roof silhouettes. Show which constraints each proposal meets and explain any shortfall.
- Check player-scale clearance, walkable routes, stair connections, interior space, lighting coverage, material use and construction difficulty. Highlight repetition and let the builder judge where variation helps.
- Offer optional AI suggestions as editable proposals. Show changes and their consequences before the builder accepts any of them.
- Support real-time co-editing, independent branches, visual comparisons, conflict resolution and shared component libraries. Add client review with comments pinned to geometry.

**Release test** — Have two builders revise separate castle wings and make competing changes to a shared gate. Compare the alternatives, resolve the gate conflict and obtain approval for a merged revision. Preserve both builders' independent work, keep review comments attached and verify that no rejected suggestion enters the export.

## 2.0 · The living project

Keep the survey, design, approved revisions, phased construction and maintenance history together. Import a fresh read-only world snapshot and compare it with the last agreed site snapshot and the current design at the same anchor.

| Construction view | Meaning | Builder action |
| --- | --- | --- |
| Green · Complete | The site matches the approved blocks, object counts, positions and details. | Confirm against the latest survey, including withdrawals. |
| Blue · Outstanding | The design changed and the site still matches the previous survey. | Include the placement or removal in the next work package. |
| Yellow · Different | A recognizable planned element has a different material, state or detail. | Inspect the changed values and accept the substitution or schedule a correction. Keep unsupported repairs visible. |
| Red · Conflict | Changes compete for the same space, a completed element is missing or a protected area changed. | Resolve explicitly before issuing affected work. |
| Purple · New on site | Construction appeared outside planned changes. | Adopt it into the design or preserve it as site context. |

Use labels and symbols alongside color. Conflicts take precedence over other categories. A substituted roof tile is a difference. A new wall blocking a planned entrance is a conflict. Exclude unresolved conflicts from work packages. Let builders adopt intentional changes into a new design revision and regenerate only outstanding drawings, material lists and placement files.

**Release test** — Import a partially built survival base with completed rooms, an unfinished wing, a substituted façade, a previously completed support now missing and a new player-built extension. Verify the locations and counts for all five conditions. Adopt the extension, accept the chosen façade and schedule the repair. Apply the approved package to a disposable copy. Reimport it and verify zero outstanding work, zero duplicate placements and zero unintended changes. The original snapshots and approved design must remain unchanged. Repeat the [installed display cases](#safe-site-changes) before accepting the baseline.

## How we will measure success

Use the [trial protocol](trials/PROTOCOL.md), [offline timer](trials/START.html) and [scoring rules](trials/scoring.js). Compare Strata with each builder’s usual Creative setup. Keep 1.1 as a historical reference. Record blocked attempts and leave unmeasured results blank.

- **Four paired briefs** — Start the cottage, terraced courtyard, occupied crossing and furnished shop from equivalent sites. Reveal a revision after each draft. For the [bridge](trials/bridge.strata), build twelve bays across 156 blocks from the surveyed terrain, widen the walking surface by two and change the pier material. Preserve the gate and protected strip. Inserting a finished viaduct tests interchange only.
- **Method** — Match builder, hardware, Java version, resource pack and brief. Include both tool orders for every brief. Use the visible editor tools. Exclude prepared solutions, recorded solutions and automated drivers. A blocked run, missing pair or missing verification prevents a pass.
- **Measures** — Time planning, drafting, revision, transfer, verification and repair separately. Exclude client wait. Log tool switches and their purpose. Review the log for external authoring or repair that the Creative edit counter misses. Site capture, controlled placement and independent verification are allowed.
- **Pass per brief** — Both median six-stage delivery time and median revision time must be strictly faster in Strata. Every matched Strata run needs independent verification, zero Creative authoring or repair actions, zero unintended changes even if repaired and no more final errors than its Creative counterpart.

**Separate acceptance checks** — Reproduce the client view on a second machine. Verify the furnished change order, protected supports and player-scale routes on disposable copies. Check fluids, rails, redstone and neighboring block updates in the target runtime. Keep evidence for each check alongside the approved design. A timer result alone cannot close these items.

**Waterfront target · Open** — Run the [published case](#waterfront-comparison) separately in Strata. Raise the quay by three blocks, widen the main street from five to nine, increase two floors to three and change spruce roofing to brick. Preserve the gatehouse and review all 40 entrances and 12 crossings. **Revision + transfer + repair must total under 1,200 seconds.** Include conflict resolution and export. Record client wait and independent placement verification separately. Require a completed, verified run with zero final errors, unintended changes or Creative edits. Report passes out of all attempts.

## 1.1 · The second draft · Shipped

| Builder task | Acceptance evidence |
| --- | --- |
| Rotate a cottage after changing its timber | The [editor workflow](tests/workflow.cpp) builds a 273-block cottage, changes the source profile, reviews 48 replacements in eight copies and verifies all 54 stair directions after a quarter turn. |
| Draw a wall without a temporary backing | [Workplane tests](tests/workplanes.cpp) cover direct placement, through-picking, shape orientation, clipping and mirror positions on and between cells. |
| Change a repeated bay with an exception | The [facade test](tests/parts.cpp) covers a 12-bay street, local changes, detachment, undo, reopening and flattened exports. [Suncrest Viaduct](examples/Suncrest%20Viaduct.strata) shows an independent gate in the middle of linked spans. |
| Estimate materials and plan the work | [Briarwind Mill](examples/Briarwind%20Mill.strata) has three named regions, clear entrances, ladders and 36 occupied levels. Compare the inventory to the occupied cells. Inspect individual levels and export a [labeled plan](examples/Briarwind%20Mill%20-%20Layer%206.png). |
| Check file compatibility | Run [the Java state comparison](tests/check-states.sh) for block orientation and [the mod reader comparison](tests/check-interop.sh) for every exported position and state in the three examples. |

The Build menu includes pivot-based radial copies, saved hotbar palettes and seeded material mixes. Mirror planes allow even widths. The layer guide can show the footprint immediately below the current level. [The user guide](README.md) covers controls, limits and project compatibility.
