# Strata field trial

Open **START.html** in a browser after extracting the whole folder. The timer, brief and scoring sheet work offline. No study results are included. Keep this folder as a master and use temporary project copies for each run. Export the session JSON before closing the page. CSV is convenient for analysis. Load multiple JSON exports in the page to compare builders.

## Match the conditions

Use the same builder, hardware, Java version, resource pack and client brief on both tools. Allow the builder's normal Creative setup, including mods and commands. Record versions, allowed tools and verifier initials. Use a fresh site for every run. Do a practice session on a different build first. Assign the same builder code and pair ID to both halves. Start half the pairs in Creative and half in Strata. Change the pair ID for a repeat. Keep task order balanced across builders. Record unfinished runs with **Record blocker**.

The four paired briefs start with the site alone. In Strata open the matching **.strata** file. In Creative place **one** of the matching site files in a disposable empty target. The two formats describe the same terrain. Use the listed minimum coordinates after placement, with no rotation or reflection. Some placement tools use the schematic origin, which can differ from its minimum corner. Check the actual corners before starting.

| Brief | Minimum corner | Maximum corner | Starting condition |
| --- | --- | --- | --- |
| Cottage | 0, 59, 0 | 24, 60, 20 | Grass and supported gravel approach |
| Courtyard | 0, 60, 0 | 47, 67, 47 | Four terraces with a protected monument |
| Bridge | 0, 60, 0 | 155, 61, 12 | Dirt bank and eleven raised dirt cells |
| Shop | 0, 60, 0 | 16, 66, 10 | Empty two-bay timber shell with protected floor |
| Waterfront | −15, −10, −7 | 111, 15, 90 | Approved district and matching original site |

The starting files for the comparison setup end in **-site.bp** and **-site.litematic**. Choose the same receiving tool and placement settings for each final verification. Preserve the pristine site copy and never test on the live build. A coordinator can keep the client revision hidden until the builder finishes the draft. The timer reveals it when the builder advances.

## Time the full workflow

1. **Planning** starts with the brief. Include site analysis, estimating and palette decisions.
2. **Draft** covers authoring through review of the first deliverable. Use the editor's visible tools. Generated solutions, recorded macros of the solution and the project's automated test drivers are excluded from this trial.
3. **Revision** starts when the new client requirement appears. Include design review, conflict decisions, material changes and preparing the final plan.
4. **Transfer** includes preparing the files and delivering them to the receiving tool. In the waterfront trial stop this stage when all reviewed change files are ready.
5. **Verification** is an independent check on a disposable target. Record appearances and dynamic behavior as well as coordinates. Include placement here for the waterfront trial.
6. **Repair** covers all corrective work and follow-up checks. Advance immediately when there are no repairs. Use **Client wait** only for time spent waiting on the client. Log every external tool switch with the tool and reason. Keep the computer awake during each run.

For each run, record the number of Creative edits used to author or repair, all unintended site changes even if subsequently repaired, and any final mismatches. Leave unmeasured counts blank in blocked or unverified runs. Missing evidence stays unverified. Keep screenshots, logs and change files with the run ID. A recorded zero means the verifier checked and found none.

## Verification checklist

- Compare final coordinates, orientation, occupied and intentionally empty cells against the approved design. Inspect the protected regions and the cells immediately outside the delivery area.
- Confirm doors, stairs, ladders, lantern supports, connected shapes, leaves and paired containers after neighboring updates. Inspect water and redstone behavior where present. Check relevant paths with a player at normal scale.
- Check the intended resource pack in daylight and at night. Inspect signs on both sides, banner colors and patterns, inventory counts, facing, supports and furniture positions. Verify there are no duplicate objects. Record any appearance or lighting discrepancy and what caused it.
- Reconcile the phases, inventories and change list. Apply the issued package once, capture a new independent survey and confirm there is no outstanding or duplicate work. Store any differences and the reason for each.
- For the waterfront, preserve the historic gatehouse from (−15, −4, −4) to (−9, 10, 4), including the passage at (−12, 2, 0). The quay starts at (0, 0, 0), runs east and rises inland toward +Z. This is a separate revision-only target. Record all 40 entrances and 12 crossings, access, clearances and earthwork totals. The original has 113,149 occupied blocks.

## Decisions

Each paired brief needs faster median delivery and faster median revision in Strata. Every paired Strata run must be verified, have zero Creative authoring or repair actions, zero unintended changes and no increase in final errors compared with the matched Creative run. Unverified runs, unpaired records and one-sided tool order leave the verdict open. A blocker is a finding to investigate.

The waterfront target is strictly under 1,200 seconds for revision, reviewed files and any repairs combined. Client wait and independent verification are reported separately. Any unintended edit, unfinished repair, unverified result or forced Creative edit prevents a pass. Scripted checks and screenshots from the test suite do not count as builder trials.
