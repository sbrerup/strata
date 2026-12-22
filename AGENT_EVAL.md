# How well can an agent use Strata?

An agent finished three design tasks with nothing but the program, the [skill](skills/strata/SKILL.md) and the starting file. It did not see the source code. This page shows what it did, how much it had to read and how long Strata took.

To use an agent yourself, start with the [agent guide](MCP.md).

## Three tasks

One agent did these in December 2026 with an earlier version. The plans, commands and checks give the same results with the current one.

| Task | Result | What went wrong, and what changed |
| --- | --- | --- |
| Make the roof of the [cottage](examples/Gabled%20Cottage.strata) lighter. Keep the pitch and ridge. | The [plan](examples/Oak%20Roof.plan.json) changes six source stairs and 48 linked ones. 27 face east and 27 west as before. The nine ridge slabs and all other blocks stay. | A check of the draft covered only a small region, and the two pictures hid the windows and door. Now a check covers the whole project, and a comparison shows two opposite sides. |
| Design a court with four entrances on an empty grid. | [Five steps](examples/Four%20Lanterns%20Court.plan.json) place [873 blocks](examples/Four%20Lanterns%20Court.strata): a stone floor of 17 × 17, three linked copies of an arch, 16 hanging lanterns and four straight ways of 16 steps. | It took 37 commands, 15 of them to look up single blocks. Two previews failed because of an overlap and a wrong number of rows. Now one command can ask for many things, and an error names the layer and row. |
| Recolor only the sails of a [mill from Litematica](examples/Briarwind%20Mill.litematic), check the way up and save an approved copy. | In ten commands, [75 white wool blocks](examples/Blue%20Sails.plan.json) became light blue. The quartz, the flag and the route with 13 steps and five blocks up stayed. The agent compared all 57,960 cells before and after saving. | The first search missed three quartz blocks and the flag. Now a search covers the whole build, and pictures of wide, thin changes show more around them. |

![Briarwind Mill before and after the change of wool](examples/Blue%20Sails.png)

These are three examples by one agent, which used better versions of the skill from task to task. They do not say how often another agent or another task succeeds.

To compare the mill, the agent first needed 68,753 bytes for the saved grid alone. [`diff`](MCP.md#save-a-reviewed-copy) now answers the same question in 223 bytes.

## What an agent has to read

Less text leaves more room for the agent’s own work. The table counts the bytes of text in the answers. The numbers are from December 22, 2026, with the current version. They are the same on every run.

| Task | All fields, 3 calls | `--compact`, 3 calls | `--compact`, 2 calls |
| --- | ---: | ---: | ---: |
| Change 54 roof stairs | 2,507 | 1,541 | 1,078 |
| Widen the viaduct to 13 blocks | 5,212 | 2,330 | 1,910 |
| Change the Waterfront to 120,143 blocks | 11,418 | 3,001 | 2,658 |

Three calls look at the project, preview the change and look at the draft. With two calls, the preview includes the look at the draft.

**Checks.** Exact expectations are the shortest way to verify a design:

| Design | Detailed answers | With `expect` |
| --- | ---: | ---: |
| [Cottage roof](trials/oak-roof.checks.json), 7 checks | 5,197 | 139 |
| Court, [9 queries](trials/four-lanterns.checks.json) or [11 checks](trials/four-lanterns.verify.json) | 7,872 | 211 |
| Mill, [7 queries](trials/blue-sails.checks.json) or [7 checks](trials/blue-sails.verify.json) | 8,417 | 139 |

**The list of tools** comes on top. It takes 7,392 bytes for nine tools with `--compact` and 15,089 bytes for all 13 without it.

**A first request from start to end**, with every byte in both directions:

| Task | All fields | `--compact` |
| --- | ---: | ---: |
| Cottage | 22,058 | 12,950 |
| Viaduct | 27,712 | 15,021 |
| Waterfront | 40,825 | 15,860 |

These are bytes, not tokens. Pictures and what the agent’s own program adds are not included.

## How long Strata takes

Middle values in milliseconds from December 22, 2026: the release build on Windows 11, Ryzen 9 5900X, Rust 1.100.1, Node.js 26.15.1. Other programs kept 34 to 57% of the processor busy, so a quiet computer may be faster. The times include sending the request and reading the answer, but not the time the model needs.

| One call in a running MCP session | Time | Calls measured |
| --- | ---: | ---: |
| Preview the cottage roof | 0.2 | 21 |
| Preview the wider viaduct | 1.9 | 9 |
| Preview the changed Waterfront | 100 | 5 |
| Trace the way upstairs in Waterfront A1 | 0.1 | 31 |
| Name the blocks at two pixels of a picture: cottage, mill, Waterfront | 0.4, 1.6, 3.3 | 15 each |

| A first request, from starting the program to the last answer | All fields | `--compact` |
| --- | ---: | ---: |
| Cottage | 24 | 23 |
| Viaduct | 29 | 28 |
| Waterfront | 139 | 132 |

These are the middle values of 12 runs each.

**Single commands** with `--agent` start the program each time. Reading the cottage roof takes 78 ms, and tracing the Waterfront route 94 ms. So ask for many things at once: the help, block and check requests for the court take 2.6 seconds as 32 commands and 0.25 seconds as three.

## Repeat the checks

[Build Strata](README.md#build-and-verification), then run this from the project folder. The tests need [Node.js](README.md#run-the-tests).

```sh
cargo test --workspace
for test in assistagent assistcommands assistmcp assisttrials; do node tests/$test.js ./target/release/strata; done
node trials/agent-bench.js ./target/release/strata
```

The benchmark prints its results as JSON. Add the path of another copy of Strata to measure both.

Checked with the current version on December 22, 2026:

- **[Offline commands](tests/assistcommands.js):** all 19 requests work and four are refused as they should be. Six more pick blocks by their properties, two stay inside a selection, and 17 wrong filters are refused. The English rules were written with these requests in mind, so they do not show how well Strata understands new ones.
- **[Agent commands](tests/assistagent.js) and [MCP](tests/assistmcp.js):** the three tasks above, saving with approval, the furnished shop and both kinds of export.
- **[Blocks](crates/assist/tests/engine/orders.rs):** Strata tries all 1,286 block IDs it knows. An agent can place 872 of them and use air to erase. The other 413 are refused.
- **[Linked copies](crates/assist/tests/engine/drawing.rs):** single changes arrive correctly in all 12 combinations of turn and mirror.
- **[The open editor](crates/assist/tests/live.rs):** a proposal of 54 stairs is accepted in part, undone, dropped and expired. Another test finds the right blocks in the picture. These tests use a window that is never shown.
- **[Codex in Assist](crates/assist/tests/codex/cases.rs):** consent, limits, corrections and sign-in, against a stand-in for Codex.

Checked in December 2026 with an earlier version and not repeated yet:

- **[The installed Codex CLI](tests/check-agent-codex.js)**, version `0.179.0-alpha.5.1`. It used every compact tool on a file, received a picture and found the same stair in it. No model answered in this test.
- **[Litematica and Axiom](tests/check-interop.sh)** themselves read every block of the court and [Lantern Walk](examples/Lantern%20Walk.strata), and all 25 lanterns had their support.

Still open are tests with real builders, more agents and the running game. The [paired trial](trials/assist.html) records the times of builders. Only the game can show how a route or a block really behaves there.
