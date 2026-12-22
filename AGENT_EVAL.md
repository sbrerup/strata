# How well can an agent use Strata?

**Three design tasks completed.** One evaluating agent revised a linked roof, designed an original courtyard and edited an imported schematic. It worked from a local executable, the [skill](skills/strata/SKILL.md) and each task’s input, without the project source. The first two tasks ended with plans and images. The third included explicit permission to save a new test copy. Original inputs stayed intact.

For regular use, start with [the command guide](MCP.md). Use `--agent` for files, `--mcp --compact` for repeated calls or **Plan → Local agent…** to see the open editor. The builder still reviews and applies live edits.

## What the agent actually did

| Brief | Result checked | Friction and change made |
| --- | --- | --- |
| Lighten the [cottage](examples/Gabled%20Cottage.strata) roof, preserving pitch and ridge | [Plan](examples/Oak%20Roof.plan.json) changed six source stairs and 48 linked stairs. All 27 east and 27 west facings, nine ridge slabs and all other cells agreed. Eight copies had zero pending updates. | A draft check covered a small region, and two adjacent views hid windows and the door. Unscoped draft checks now cover the project. Comparisons default to opposing views. |
| Design a four-entry court on a blank grid | [Five steps](examples/Four%20Lanterns%20Court.plan.json) produced [873 blocks](examples/Four%20Lanterns%20Court.strata), a 17 × 17 stone floor, three linked rotations, 16 hanging lanterns and four straight 16-step paths without doors or ladders. | The agent used 37 Strata commands, including 15 separate material lookups. Two preview retries fixed an overlap and an inconsistent row count. The fourth preview refined the arch. Help, lookups, checks and previews now accept grouped requests. Pattern errors identify the layer and row. |
| Recolor just the sails in a [Litematica mill](examples/Briarwind%20Mill.litematic), verify the climb and save an approved copy | In 10 commands the agent compared all 57,960 grid cells before saving and after reopening. [Exactly 75 white wool blocks](examples/Blue%20Sails.plan.json) turned light blue. The 21 quartz blocks, four flag blocks and the route with 13 horizontal and five vertical moves stayed intact. | The first draft search missed three quartz blocks and the flag. The agent specified wider bounds. Block searches now cover the whole build unless scoped, and framing accounts for wide, thin edits. [Regression checks](tests/assistagent.js) repeat this on the original import. |

![Briarwind Mill before and after the wool change, with the flag and surrounding buildings in frame](examples/Blue%20Sails.png)

The same evaluator used successive versions of the skill. These are three worked examples with feedback between runs. They give no success rate for unfamiliar models or tasks. No paid planner turn or live online provider was used for the integration tests.

The agent used local scripts to compare full grids. In the mill trial the saved grid alone took 68,753 bytes. I added a [file comparison](MCP.md#save-a-reviewed-copy) and replayed the plan against the agent’s saved copy. The 223-byte JSON reply confirmed the same design, metadata and IDs. Comparing the original directly with the copy reported the 75 wool replacements. The regression test keeps both methods to check that they agree.

**Further scripted tests** covered a [furnished shop revision](MCP.md#revise-a-furnished-counter) and [file delivery](MCP.md#export-a-blueprint-or-schematic). The shop exposed 20 furnishing tasks. Two steps changed one sign and added 12 diamonds to the east counter. The other bay and all eight object identities survived reimport. A separate export contained five intentional clear cells and no occupied blocks. Both encoders preserved the instructions and warned before writing.

## What the agent had to read

Measured on December 18, 2026 using the release build and the saved pre-change executable. Each value is the sum of UTF-8 bytes in the first MCP text item of each tool response. Lower values leave more room in the agent’s context. These are byte counts. Model tokenization, client-added prompts, images and reasoning time are outside this measure.

| Task | Original, 3 calls | Full, 3 calls | Compact, 3 calls | Compact, 2 calls | Reduction vs original, 2 calls |
| --- | ---: | ---: | ---: | ---: | ---: |
| 54 roof stairs | 8,066 | 2,507 | 1,541 | 1,078 | 86.6% |
| Widen viaduct to 13 blocks | 10,691 | 5,212 | 2,330 | 1,910 | 82.1% |
| Revise Waterfront to 120,143 blocks | 16,218 | 11,418 | 3,001 | 2,658 | 83.6% |

The three calls are inspection, a structured preview and draft inspection. Full mode uses the original call arguments and limits the default change samples to three. Compact runs request short project indexes. The two-call version also omits repeated input steps and attaches the draft inspection to the preview. It checks the same report and draft index as the three-call compact run. All paths check target counts and zero issues. Additional context and cell lists remain available on demand.

For the [seven roof checks](trials/oak-roof.checks.json), the ordinary batch returned 5,197 text bytes. Paging to one sample per region reduced this to 1,096. Asking Strata to verify exact fields with `expect` took 139 bytes for seven confirmations. The corresponding requests took 547, 607 and 752 bytes. Use exact checks when the requirement is known. A mismatch identifies the query, expected value and actual value and preserves the previous draft.

The [courtyard](MCP.md#try-a-design) and [mill](MCP.md#revise-an-imported-schematic) examples offer both detailed reads and checks against the brief. The courtyard’s nine detailed results took 7,783 bytes and its eleven confirmations took 199. The mill’s seven results took 8,328 bytes or 127 for the confirmations. These sizes cover the JSON `results` array alone. The short form omits coordinates and paths. Both versions produced identical reports, review tokens and PNGs for each design. A test replaced the stone floor with stone bricks and the floor check failed even though the block count stayed the same.

**Discovery costs extra.** The original nine-tool listing took 9,534 bytes for the complete JSON-RPC reply. Full discovery now takes 15,089 bytes for 13 tools. The compact read-only listing takes 7,392 bytes for nine tools by deferring operation fields to `describe_step` and omitting convenience wrappers and saving. A client that needs many schemas may benefit from the full listing. The [raw observations](trials/agent-results.json) retain request, reply and text sizes separately, including the structured copy in each wire reply.

## First request in a new process

The text comparison omits setup. This replay counts **every byte on the wire in both directions**, including initialization, newlines, the tool catalog and duplicate structured results. Both clients use three tool calls. The compact client spends one on `describe_step` and combines the preview with its verification. The original client takes the operation fields from its full catalog and reads the draft separately.

| Design | Original bytes | Full bytes | Compact bytes | Fewer bytes vs original | Original ms | Full ms | Compact ms |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Cottage | 27,828 | 22,058 | 12,950 | 53.5% | 18.96 | 19.83 | 19.46 |
| Viaduct | 33,418 | 27,712 | 15,021 | 55.1% | 24.63 | 21.66 | 21.40 |
| Waterfront | 45,189 | 40,825 | 15,860 | 64.9% | 365.50 | 336.90 | 316.62 |

Timings are medians from process launch through the last parsed result, excluding shutdown and model time. After one warm-up per mode, the script rotated the order for 12 rounds so each mode ran first equally often. Compact ran faster than the original in 7 of 12 cottage rounds, 9 of 12 viaduct rounds and 11 of 12 Waterfront rounds. The difference between the two cottage medians was less than a millisecond. The [raw results](trials/agent-results.json) include every round.

An earlier run grouped by mode measured a slower first Waterfront result for compact (373 ms vs 346 ms original). Timings vary with host load. The byte counts were stable in both runs.

## Time inside the local tools

Medians in milliseconds on Linux x86-64, Ryzen 9 5900X, GCC 16.2, Qt 6.12.1 and Node 26.15. Measurements include local process communication and JSON parsing. The MCP sessions load the project once. Each row skips one warm-up and times the same arguments on both versions.

| Request | Repetitions | Original | Current full |
| --- | ---: | ---: | ---: |
| Cottage preview | 21 | 1.49 | 0.85 |
| Viaduct preview | 9 | 4.88 | 2.38 |
| Waterfront preview | 5 | 388.45 | 371.68 |
| Waterfront A1 route, full path | 31 | 7.68 | 0.20 |

New CLI processes took a median 16.2 ms for help, 15.9 ms to load the cottage and read its roof map, and 34.2 ms to load Waterfront and trace A1. Each uses 15 fresh processes after warm-up.

The courtyard replay took **562 ms in 32 processes and 57 ms in three**. Both used the current executable. The replay covers eight help topics, 15 material queries and [nine checks](trials/four-lanterns.checks.json), measured over seven repetitions. Grouped help gives shorter signatures. The script compares the material and check results for equality. It excludes the first discovery call and four design previews. This estimates the avoidable command overhead in the trial, with no claim that a fresh agent would complete the design in three calls.

After an initial two-angle image, identifying the two visible blocks at the same pair of pixel coordinates took 0.20 ms on the cottage, 2.64 ms on the imported mill and 16.11 ms on Waterfront. The 15 repeated picks per design reused the loaded textures. Both pixels hit on every repetition, with the same coordinates, block states and face normals. These calls returned text alone.

## Repeat the checks

After [building](README.md#build-and-verification), run from the project directory.

```sh
ctest --test-dir build --output-on-failure
node trials/agent-bench.js ./build/strata
# Supply a saved earlier executable to measure both on the same host.
node trials/agent-bench.js ./build/strata /path/to/earlier/strata
# Optional, with a compatible local Codex executable.
node tests/check-agent-codex.js ./build/strata
# Include a temporary editor and a real local socket.
node tests/check-agent-codex.js ./build/strata --live
./build/strata --snapshot 1520 970 --check-ui --assist-check
```

- On the original [offline command set](tests/assistcommands.js), the parser completed 6 of 19 supported requests at the first measurement and 19 of 19 after tuning. It passed four expected refusals. An additional six state-filter cases, two selection scopes and 17 expected refusals exercise precise targeting. The first measurement used an intermediate build after the CLI existed. These prompts were used to tune the English rules, so the result measures regression coverage.
- The [installed-client check](tests/check-agent-codex.js) used Codex CLI `0.179.0-alpha.5.1` with an empty temporary profile. It called every compact file tool, checked the roof, received a PNG and identified the corresponding source stair in both panels. With `--live` it registered the server, connected to a temporary editor, read an extra unsaved block, rejected a stale snapshot, submitted a 54-stair draft, verified 274 blocks and lost access on editor closure. A second isolated thread accepted the five optional planning schemas. No model turn started. The [simulated provider](tests/codexfixture.js) tests consent, corrections, budget limits, wrong-turn calls, furnishing restrictions, refinement and undo.
- The [placement tests](tests/assist.cpp) tried every ID in the bundled 1,286-entry registry. The agent interface admitted 872 placeable IDs and air for erasing. It refused 413 other entries. It also checked edits to individual linked details under all 12 combinations of four turns and three mirror choices, including exceptions.
- The [live editor test](tests/assistlive.cpp) verified the builder’s actual acceptance of six source changes from a 54-stair proposal, undo, dismissal, expiry and a new session. A synthetic texture pack with a transparent hole changed both the image and the pick. The graphics check compared clean PNGs and 25 pixel picks per view with the native viewport at 1520 × 970 and 1920 × 1200, including downscaling. Picking from an expired camera failed as intended.
- All nine release suites and the address and undefined-behavior sanitizer runs passed with local sockets enabled. Leak detection was disabled for the Qt runs. Restricted environments can skip the socket test. Six suites also passed in a temporary home without game assets, where rendered views warn about fallback textures.
- [Java interoperability checks](tests/check-interop.sh) compared both mod formats for every block in the courtyard and [Lantern Walk](examples/Lantern%20Walk.strata) and verified the supports of all 25 lanterns. Use the full graphics walkthrough and [Java setup](README.md#build-and-verification) for these checks.

The remaining evidence requires real builders, live model requests or the target game. Use the [paired trial](trials/assist.html) to record planning, transfer, verification and repair time separately. Static route and placement checks cannot establish behavior in a running world.
