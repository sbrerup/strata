# Strata editor UX review

The most costly problem was choosing the wrong cell during an ordinary edit. A user could point through a gap, drag across a shallow surface or release the mouse quickly and get a different result from the one they intended. The first priority was making the target predictable, the change visible and the gesture reversible.

## Placement

| What failed | Change | How to verify |
| --- | --- | --- |
| The whole cell intercepted clicks on partial blocks. | Build and Play intersect the transformed pieces of a model. The outline follows the silhouette and highlights the contact face. | Aim above a bottom slab or under a fence rail. The surface behind it should be reachable. |
| Drawing from the center of the first cell shifted strokes at shallow angles. Fast releases could lose the last block. | A stroke stays on the contact plane, fills gaps between events and includes the release point. Leaving the viewport interrupts interpolation. | Drag across a wall and back. Undo once. Start another stroke and press Esc while holding the mouse. Prior undo and redo history should survive. |
| A plain preview hid orientation and the other half of a pair. | A fresh one-block brush follows the face. The preview shows the selected half, axis, heading or hinge where applicable. Both halves of a bed or door appear together. Sampled and explicit states keep their orientation. | Point high and low on a wall with stairs. Press R with no selection to pin the rotated state. Choose the material again from All blocks to resume alignment. |
| Dragging from a corner could repeat its bend down the whole row. | The stroke keeps its heading and contact height. Automatic stairs, doors and lanterns check each new position for corners, hinges and hanging supports. | Draw a row between two perpendicular stairs. The middle stays straight, and the original stairs keep their states. |
| Hidden, occupied or mirrored cells could produce a surprising result. | A one-block stamp checks its full footprint before writing. A blocked target shows the reason. Ctrl explicitly targets the grid and identifies an occupied cell. Larger brushes and shapes retain their overwrite behavior. | Lower Clip Y through the upper half of a proposed door. Try an occupied mirror destination. Neither click should leave a partial edit. |
| The next preview could cover the finished block. A long drag had no sound until release. | A short outline marks the edit. The next preview stays faint at rest and brightens on movement. Material sounds follow each new contact in a slow drag. Rapid steps share a sound within 72 ms. | Draw a row of stairs, pause over the last stair, then move. Another click works immediately, including while feedback is visible. |
| First-person clicks gave little warning of conflicts. | Play distinguishes placement, merging, opening and blocking. The reticle, held item and textured fragments respond to completed actions. | Place and open a door. Hold Shift to preview building against it. Try placing a solid block where you stand. |

Face alignment, connections and pairs default on in **Build → Placement settings**. The editor allows floating constructions. Play checks common support and body collisions. **View → Reduce motion** turns off placement pulses, hand swings, walking sway and break fragments. **M** toggles the optional SDL3 material sounds. These preferences stay on the computer.

## Interface

| Area reviewed | Findings and changes |
| --- | --- |
| Header, menus, tool rail, viewport, status and hotbar | At 980 × 670 the camera controls competed with the axis widget and the build could sit under the hotbar. The header now collapses the wordmark, framing leaves room for controls, and long feedback wraps. Undo names the edit. Selection-only and clipboard commands reflect availability. |
| Camera and aiming | Small mouse movements turned the camera too far. By default, 100 logical pixels now turn the camera about 23° in orbit, 10° in free cam and 8° in Play. F7 adjusts all three together. Choose 100% to restore the previous rates. |
| Block library, inventory, favorites and palettes | Searching in reverse word order could miss a material. Use `/`, type `stairs oak`, then Down, arrows and Enter. F toggles a favorite on a tile. Small icons are centered and scaled. New stems and tripwire use recognizable item sprites. Glass now reads structured sprite references from the client. |
| Selection, paste, symmetry, shapes, generation and terrain | Tool hints describe the next step. Dimensions and warnings stay inside the viewport. The largest dialogs fit the compact editor. The district table scrolls the active plot into view. |
| Parts, details, lighting and block states | Empty lists explain what to select. Inapplicable actions are disabled. Typed block IDs update the property controls and validation immediately. Changing the ID clears permission to use an unverified state. |
| Project, survey, revisions, team and construction | Blank project names are rejected. Descriptions can span lines. Selection, empty history, protection and progress states expose usable actions. Keyboard activation works in review tables. |
| Assist, help and onboarding | The Assist panel scrolls on short displays. F1 searches grouped controls for the current mode. The in-app tutorial and example images reflect the revised editor. |

## Measurements

Three consecutive Release runs on Linux with Qt 6.12.1 and a GeForce GTX 1080 Ti. Each entry gives the range across runs in milliseconds. The window was 1366 × 768 with a 975 × 675 editor viewport. Play used the whole window.

| Operation | Samples per run | Median | 95th percentile |
| --- | ---: | ---: | ---: |
| Editor stair placement and removal, input only | 64 | 0.170–0.173 | 0.186–0.188 |
| Editor stair input through framebuffer readback | 64 | 0.953–0.960 | 1.016–1.042 |
| Play stair input through framebuffer readback | 64 | 1.178–1.181 | 1.239–1.247 |
| Fence stroke step, input only | 64 | 0.035–0.036 | 0.064–0.065 |
| 49 × 49 × 49 solid brush hover through readback | 16 | 0.742–0.757 | 0.954–0.979 |
| Moving that brush by one cell, input only | 32 | 0.150–0.151 | 0.161–0.164 |

The stair test places and removes a top stair at each of 32 wall positions above the 9,869-block mill. Each step checks the resulting block state. The largest solid brush preview took 6.65 ms median in a development run before restricting the mesh to exposed faces. A first stamp writes 117,649 cells in about 6.0 ms. The next axial step visits only the new 2,401-cell slice.

On an 8,388,608-block survey at 1520 × 970, the median hover took 0.060 ms and rendering with readback took 2.53 ms over 35 frames.

In Play, a simulated 10-pixel swipe delivered as 1, 2, 10 or 20 events turned the camera 0.802° at the new default, in either direction. Previously, a burst arriving before the system recentered the pointer could count part of the movement more than once. Play now tracks each change in position and recenters only near an edge.

## Coverage and limits

The [native interaction checks](tests/ux.cpp) captured 93 views including 34 dialog openings, menus, tabs, all tool panels, small-window layouts and placement sequences. Layout checks passed at 100%, 150% and 200% scale. [Play checks](tests/play.cpp) cover mouse sensitivity, movement, inventory, interaction, blocked placements and return to the editor. The [full graphics checks](tests/gui.cpp) also verify visible pixels in all 1,282 catalog thumbnails, a dense 2,048,000-block build and export round trips.

The original placement checks passed on SDL3 and silent builds. The [agent evaluation](AGENT_EVAL.md) adds coverage for live editor sharing, offline plan review, camera changes and pixel picking. The installed Java tools checked Axiom and Litematica exports and reported zero rotation or mirror errors across 35,708 states using the project's documented mirror exceptions. See [build and test commands](README.md#build-and-verification).

These are scripted Qt events and native OpenGL captures. Timings exclude physical input, display presentation and sound output. Audio tests use a dummy device. Human playtesting, other GPUs, platform file pickers and live online services remain outside this check. Special client renderers, rotated model boxes and missing-resource placeholders can differ from the target game.
