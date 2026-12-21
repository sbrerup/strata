# Strata Assist

Press **Ctrl+K** or choose **Plan → Strata Assist**. Codex is selected by default. Opening Assist starts no sign-in and sends no project data. To work with Claude on a Claude subscription, [connect Claude Code](MCP.md#set-up-mcp-once) through **Plan → Local agent…** instead.

## Connect Codex

1. Choose **Connect Codex**. Strata checks the account in the local Codex installation. If you're signed out, complete **Sign in with ChatGPT** in the browser. An eligible [ChatGPT plan provides subscription access to Codex](https://learn.chatgpt.com/docs/auth#openai-authentication).
2. Once your plan appears, open **File → Open example → Gabled Cottage**. Select **Roof profile** in **Parts** and return to Assist. Try *Give the roof a warmer, lighter finish. Keep the ridge, pitch and every linked section consistent.*
3. Press **Ctrl+Enter** or **Preview proposal**. Check the account, workspace and project summary. **Show full request** reveals the exact project data. Choose **Send to Codex** to use your Codex allowance. Each refinement has its own confirmation.
4. Inspect the proposal in 3D. Use **Refine** for another version. To include a pair of views, select **Send two preview angles with refinement**. **Apply** commits the reviewed change in one undo step.

![Connect Codex in Strata Assist with the linked cottage roof selected](examples/Connect%20Codex.png)

**Account and privacy.** Strata uses [Codex App Server](https://learn.chatgpt.com/docs/app-server#authentication-modes) over a local process. Codex manages sign-in and credentials. Strata keeps the account identity in memory while connected and checks it again before each request. **Disconnect** clears the Strata connection and leaves the shared Codex sign-in intact. Connect again when you next launch Strata.

Each request starts a temporary, read-only Codex session with built-in tools and MCP servers disabled. Codex receives the reviewed context, prompt and optional image. For small selections, the context can include a map of exact block states and positions, up to 512 cells and 4 KiB. **Show full request** lets you check the map before sending. **Refine** also sends the selected plan and previous findings, including any validation error.

**Let Codex inspect geometry and test drafts for this request** is off by default. When checked, Codex can make up to eight [tool calls](https://learn.chatgpt.com/docs/app-server#dynamic-tool-calls-experimental) against a temporary copy. It can read regions across the project, look up block states, test edits, trace routes and check support. Those results can include coordinates and survey geometry outside the selection. Strata limits the extra replies to 16 KiB each and 64 KiB in total. The tools send no further images or files. Codex can reference a tested plan directly. Strata recalculates each returned plan before review. No tool can apply or save it.

**Setup and troubleshooting**

- Strata looks for the `codex` executable on your PATH, then checks `/usr/lib/chatgpt/resources/codex` on Linux. Set `STRATA_CODEX_BIN` to an absolute executable path if needed. The [Codex CLI](https://learn.chatgpt.com/docs/cli) is installed separately.
- If **Connect Codex** reports a read-only profile, launch Strata from your desktop and check that Codex can write to `CODEX_HOME` (usually `~/.codex`, or `%USERPROFILE%\.codex` on Windows). You can select and copy the error under the Assist button.
- If Codex uses an API key, Strata stops before sending. Use the ChatGPT sign-in in Codex and reconnect when ready. This can affect other apps sharing that Codex profile. **Custom endpoint** is a separate choice.
- Strata briefly waits if Codex is still looking up your workspace. If the account or workspace changes, reconnect and review the destination. If you hit a usage limit, check your Codex plan. Strata never retries through a paid API key.
- The integration requires a Codex app server with isolated dynamic tools. This feature is experimental. If the server cannot confirm isolation, Strata stops before sharing project data. Update the Codex installation and try again.

## Compare three castles

For a repeatable walkthrough, select **Offline commands** in the provider menu. This mode uses built-in English rules and procedural generators. Codex may suggest different designs.

1. Start a blank project with **Ctrl+N**. Press **Ctrl+K** and ask **Show three Japanese castle designs**.
2. Select **Battlements**, **Peaked towers** or **Spires** under the viewport. A compact window uses a list. Drag to orbit and scroll to zoom. **Frame** restores the framing.
3. Check the dimensions, materials and findings on the right. **Apply** adds editable blocks and parts. **Discard** leaves the project alone. In the editor, **Ctrl+Z** reverses the entire accepted change.
4. Open **Parts** to work on the linked towers. Save as a Strata project to keep links, notes and future steps.

![Strata comparing three Japanese castle designs in a 3D review](examples/Assist%20Castle.png)

The first design has 3,903 blocks. Open **File → Open example → Assist Castle** or use the [project](examples/Assist%20Castle.strata), [Litematica schematic](examples/Assist%20Castle.litematic) or [Axiom blueprint](examples/Assist%20Castle.bp).

## Revise an existing build

Open **File → Open example → Gabled Cottage**. In **Parts**, select **Roof profile**. Ask **Make the whole roof lighter. Keep the ridge and pitch.** Compare oak and birch. Turn off **Include 8 linked copies** to change six source stairs. Turn it back on for all 54. The nine ridge slabs stay in place. A hand edit or an excluded region in a copy can reduce the total. Review the skipped count.

![Gabled Cottage with an oak roof and controls for linked copies](examples/Assist%20Roof.png)

**Before** and **Preview** keep the same camera. **Changes** outlines up to 2,048 changed cells. Blue marks additions and replacements. Red marks removals. The totals cover the full edit. Use **Refine** with a follow-up such as *Use birch instead*. Each proposal is recalculated from the original project. **Edit steps** lets you change the [operation fields](src/assist.h) directly and recalculate.

| Start here | Try this request | What to check |
| --- | --- | --- |
| Blank project | Build a Nordic house with a garden | Choose **Through step 1** to approve just the house. |
| Blank project | Show three market variations | Compare awnings and linked stalls. |
| Selected footprint | Build a roof then check the build | Inspect the ridge above the footprint and any support findings. |
| Suncrest Viaduct | Widen Road and parapets by 2 along Z, repeat center | Check the centered deck, original gate and 13,916 final blocks. |
| Waterfront | Why can’t I reach upstairs in A1? | Inspect the route or obstruction. **Show route in editor** keeps the path visible. |
| Waterfront | Raise the quay by three, widen the street to nine, increase to three floors and use brick roofing | This revises the whole district. Review the gatehouse, 40 entrances and 12 crossings. |
| Priced selection | Reduce cost by 25% | Check the proposed material substitution and achieved savings. |
| Solid, unlinked selection | Reduce survival material requirements by 25% while keeping the silhouette | Check the enclosed blocks that would be removed. A thin shell may offer no savings. |

### Choose the scope

For a new design, start on a blank grid or select an empty volume. A one-layer selection acts as a footprint. The front faces negative Z. On a blank grid you can include dimensions in X × Y × Z order. Each axis is limited to 128 blocks per generated section.

Generators cover houses, castles, markets, towers, interiors, gardens, entrances, roofs and floors. Interiors can reuse the selected floor. **Generating a roof replaces the selected roof volume** and a pitched ridge can rise above it. A floor replaces the bottom layer only. To change just the material, ask to replace one block type with another of the same shape.

For an existing build, select a region or name a part. Checks and routes can also use the project as a whole. A route uses feet coordinates, for example *Route from -5,6,2 to -5,11,1* in Briarwind Mill. The route and build checks approximate game behavior. Verify placement and movement in the intended game version.

### Draw or revise offline

With **Offline commands** selected, try *Draw a hollow box of stone from -4,0,-3 to 4,5,3*, *Place a sea lantern at 1,3,2*, or *Fill the selection with glass then stack 4 linked copies along -Z with gap 1*. On an existing project, name a part or select the intended cells. **Refine** can adjust the material with *Use birch instead* or add an edit to the current draft. Check the planned steps to see how Strata interpreted the request.

On the cottage try *Replace only the west-facing spruce stairs with oak stairs in the whole roof.* The direction describes the block’s facing. Three matching source stairs and 24 in copies change. For positions like the west side of a building, select that region or give an explicit area in a plan.

For exact geometry, paste a [JSON plan](MCP.md#propose-changes) into Offline commands. You can also drop a `.plan.json` onto the editor or choose **Plan → Local agent… → Review plan file…**. These paths work without connecting an account or sharing the editor. Strata recomputes the changes on the open project and ignores any supplied report. Try [Lantern Walk](examples/Lantern%20Walk.plan.json) on an empty grid and inspect its [cutaway](examples/Lantern%20Walk.png).

Choose **Copy plan** in the review to take the exact steps to an agent or save them as a `.plan.json` file. It copies the current option, linked-copy setting and steps through the selected milestone. If the plan uses your selection, the copied steps include its coordinates. Keep the original project for replay. Copying leaves the design untouched.

For an example with furnishings, open **File → Open example → Furnished Shop** and drop [East Counter.plan.json](examples/East%20Counter.plan.json) onto it. Review the sign and diamond stock separately from building materials. [Furnishing reads and edits](MCP.md#revise-a-furnished-counter) are available to local clients. The optional Codex planning tools omit them.

For ongoing work with an external client, [set up MCP once](MCP.md#set-up-mcp-once). Connect with a fresh pairing code for each sharing session. The client can inspect unsaved work and send a proposal to Assist. When reviewing a linked drawing, pattern or material mix, turn **Include linked copies** on or off to see the effect. Check the findings for skipped copies before applying.

### Save project decisions

**Project notes** stores a style, comma-separated palette, client brief, decisions and unit prices in the project. Offline commands use supported styles and materials. **Image…** suggests materials by matching colors locally. Explicit materials in the request take priority over the image and saved palette. An image supplies design guidance, with no automatic reconstruction of its geometry.

Set prices one per line, for example `spruce_stairs=3` and `oak_stairs=1`. Unpriced items cost one unit. Cost optimization looks for a single cheaper compatible substitution. Item optimization removes fully enclosed structural blocks. Both report the measured result against the target. Unmet targets can still yield a proposal.

Use **Plan → Survey and site changes** to protect landmarks. Written notes guide a model. Only explicit protection regions enforce placement restrictions.

### Continue a commission

Join instructions with *then* for up to 12 ordered steps. Choose **Through step 2**, for example, to apply just the first two steps. When later edits remain, leave **Save remaining steps in project** checked. Save the project. After reopening it, choose **Continue commission…** in Assist to recheck the next steps against the current build. They require a new review. The project keeps one pending commission.

## Connect a model

1. For a separate model service, select **Custom endpoint** in Assist and click its settings icon. Enter the full URL of a Chat Completions endpoint, its model ID and an optional bearer token. Use HTTPS for a hosted provider. A loopback server can use HTTP, for example `http://127.0.0.1:8080/v1/chat/completions`.
2. Choose a model that supports JSON object responses. Image requests also require image input. Session settings last until Strata closes. For launch defaults, set `STRATA_AI_URL`, `STRATA_AI_MODEL` and optionally `STRATA_AI_KEY` in the process environment. Keep keys out of project files and notes.
3. Preview your request. Review the destination, prompt, project summary and any image before pressing **Send request**. The summary can include coordinates, part names, prices, protected areas, notes, materials and an exact map of a small selection. Refinement can also include the previous plan and findings.
4. To get visual feedback on a proposed change, select **Send two preview angles with refinement**, describe the revision and click **Refine**. Review both views before sending. They can show signs and display text. Inspect fine shapes, objects and lighting in the desktop viewport.

The model can propose up to three plans using the same operations as the editor. Strata validates them locally. Unknown operations, unsupported materials and conflicts can stop a proposal. Review the actual area, block counts and findings even when the proposal passes. A request never applies an edit automatically.

For an external agent, use the [file commands or MCP](MCP.md) for a saved build, or [share a live session](MCP.md#work-in-the-open-editor) for unsaved work. The builder reviews live changes in Assist. A file client can save only to a new native project after approval.

## Measure revision time

Open [the paired trial](trials/assist.html) locally. Start each manual and assisted run from the same original project. Record revision, transfer, verification and repair time and export the records before closing the tab. The [automated checks](tests/assisttrials.js) verify the target counts and timer behavior. Builder timings and in-game acceptance are still open.
