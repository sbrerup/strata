# Strata Assist

Describe a change in words, look at it in 3D, then click **Apply**. Nothing in your build changes before that. One **Ctrl+Z** takes the whole change back.

Press **Ctrl+K** or choose **Plan → Strata Assist**. There are three ways to get a proposal.

| Way | What it needs | Where you type |
| --- | --- | --- |
| [Claude](#work-with-claude) or another agent | Claude Code and your Claude subscription | In Claude. You review in Strata. |
| [Offline commands](#compare-three-castles) | Nothing. Strata starts with this choice. | In Assist |
| [Codex](#connect-codex) | The Codex CLI and a ChatGPT plan | In Assist |

## Work with Claude

Do this once.

1. In Strata, choose **Plan → Local agent…** and click **Copy Claude Code setup**.
2. Paste the command into PowerShell (on Linux, a terminal) and press **Enter**.

From then on:

1. Open your project in Strata and start a new Claude session.
2. Tell Claude what you want, for example *Look at the project I have open in Strata and make the roof lighter.*
3. When Strata says **Agent proposal ready**, press **Ctrl+K**. Look at the change and click **Apply** or **Discard**.

Claude can see your unsaved work, but it cannot change the build. You can also say “the block I’m holding” or “what I see in the 3D view”. [Work in the open editor](MCP.md#work-in-the-open-editor) has the details, the Claude desktop app and the switch that keeps agents out.

## Compare three castles

This works without an account and without a network. **Offline commands** follow built-in English rules, so the same request always gives the same proposal.

1. Press **Ctrl+N** for a blank project, then **Ctrl+K**.
2. Click **Compare three Japanese castles** under **Try a request**, or type *Show three Japanese castle designs*.
3. Click **Preview proposal** or press **Ctrl+Enter**.
4. Choose **Battlements**, **Peaked towers** or **Spires** under the picture. A small window shows a list at the right instead. Drag to orbit and scroll to zoom. **Frame** brings the whole design back into view.
5. Check the materials and findings at the right. **Apply 3,903 block changes** builds the first castle. **Discard** leaves the project alone.

![Three Japanese castle designs in the review](examples/Assist%20Castle.png)

The castle comes with named parts, so you can edit its linked towers in **Parts**. Save it as a Strata project to keep the links. The finished castle is under **File → Open example → Assist Castle**, and also as a [project](examples/Assist%20Castle.strata), a [Litematica schematic](examples/Assist%20Castle.litematic) and an [Axiom blueprint](examples/Assist%20Castle.bp).

## Revise an existing build

1. Choose **File → Open example → Gabled Cottage** and select **Roof profile** in **Parts**.
2. In Assist, ask *Make the whole roof lighter. Keep the ridge and pitch.*
3. Compare oak and birch. Each one changes 54 stairs: six in the source and 48 in its linked copies. The nine ridge slabs stay.
4. Turn off **Include 8 linked copies** to change only the six source stairs.

![The cottage with an oak roof and the switch for linked copies](examples/Assist%20Roof.png)

**Before** and **Preview** keep the same camera. **Changes** marks new and replaced blocks in blue and removed blocks in red.

To go on from a proposal, type a wish such as *Use birch instead* and click **Refine**. **Edit steps…** opens the plan as text. After an edit there, **Recalculate** works it out again from the original project. If a copy was edited by hand or has an exception, it can be skipped, so read the count of skipped blocks.

### More requests to try

| Start with | Ask for | What to look at |
| --- | --- | --- |
| Blank project | Build a Nordic house with a garden | Choose **Through step 1** to build only the house. |
| Blank project | Show three market variations | Three kinds of awnings |
| Selected footprint | Build a roof then check the build | The ridge rises above the footprint. |
| Suncrest Viaduct | Widen Road and parapets by 2 along Z, repeat center | The road becomes 13 blocks wide. The build has 13,916 blocks afterward. |
| Waterfront | Why can’t I reach upstairs in A1? | The route, or what blocks it. **Show route in editor** keeps it visible. |
| Waterfront | Raise the quay by three, widen the street to nine, increase to three floors and use brick roofing | This changes the whole district. Check the 40 entrances and 12 crossings. |
| Briarwind Mill | Route from -5,6,2 to -5,11,1 | A climb with 13 steps and five blocks up |
| Gabled Cottage | Replace only the west-facing spruce stairs with oak stairs in the whole roof. | 27 stairs change, three in the source and 24 in copies. |
| Selection with [prices](#save-project-decisions) | Reduce cost by 25% | The cheaper material and the real saving |
| Solid selection without links | Reduce survival material requirements by 25% while keeping the silhouette | The hidden blocks that would go. A thin shell may offer nothing to save. |

**Try a request** in Assist always lists three requests that fit the open project.

### Choose the scope

- **New design:** start on a blank grid or select an empty volume. A selection one layer high counts as a footprint. The front faces north (negative Z). You can also name a size as X × Y × Z, up to 128 blocks per side.
- **Existing build:** select a region or name a part. Checks and routes can also cover the whole project. A route uses the coordinates of the feet.
- **What Assist can generate:** houses, castles, markets, towers, interiors, gardens, entrances, roofs and floors.

**A generated roof replaces everything in its selected volume**, and a pitched ridge can rise above it. A floor replaces only the bottom layer. To change just the material, ask to replace one block with another of the same shape.

Routes and build checks follow the rules of the game closely, but only the game itself can confirm them.

### Draw or revise offline

These requests also work with **Offline commands**:

- *Draw a hollow box of stone from -4,0,-3 to 4,5,3*
- *Place a sea lantern at 1,3,2*
- With a selection: *Fill the selection with glass then stack 4 linked copies along -Z with gap 1*

“West-facing” means the direction a block faces. For the west side of a building, select that region.

If Strata does not understand all of a request, it says so and changes nothing.

### Use a plan file

A plan is a small JSON file that lists the exact steps. An agent can write one, and you can review it without the agent. Drop a `.plan.json` file onto the editor or choose **Plan → Local agent… → Review plan file…**. You can also paste the JSON into Assist while **Offline commands** is selected. Strata works out the changes on the open project again and ignores any report in the file.

- Try [Lantern Walk](examples/Lantern%20Walk.plan.json) on an empty grid and look at its [cutaway](examples/Lantern%20Walk.png).
- For signs and chests, choose **File → Open example → Furnished Shop** and drop [East Counter.plan.json](examples/East%20Counter.plan.json) onto it.

**Copy plan** in the review copies the steps you see, with your choice for linked copies. If a step used your selection, the copy holds its coordinates. Keep the original project if you want to repeat the plan. [All operations and their fields](MCP.md#propose-changes) are in the agent guide.

### Save project decisions

Click **Project notes** in Assist to save a style, a material palette, the client brief, decisions and item prices in the project. Offline commands use the style and palette. Codex and agents such as Claude also read the brief and decisions.

- **Prices** go one per line, for example `spruce_stairs=3` and `oak_stairs=1`. Items without a price cost one unit.
- **Reduce cost** looks for the one cheaper material that saves most. **Reduce materials** removes blocks that are enclosed on all sides. Both show the result next to your target, also when they miss it.
- **Image…** picks matching materials from a picture, on this computer. Materials that you name in the request come first. The picture is a guide for the style. Strata does not rebuild what it shows.

Notes guide a proposal, but they do not protect anything. To protect a landmark, choose **Plan → Survey and site changes…**.

### Continue a commission

1. Join up to 12 steps with *then*.
2. In the review, choose for example **Through step 2** to apply only the first two steps. Leave **Save remaining steps in project** checked.
3. Save the project.
4. Later, open it again and click **Continue commission…** in Assist. Strata checks the remaining steps against the build as it is then, and you review them again.

A project keeps one unfinished commission at a time.

## Connect Codex

This needs the [Codex CLI](https://learn.chatgpt.com/docs/cli) on your computer and a [ChatGPT plan that includes Codex](https://learn.chatgpt.com/docs/auth#openai-authentication).

1. In Assist, change **Offline commands** to **Codex** and click **Connect Codex**. If you are signed out, sign in with ChatGPT in the browser. Your plan then appears in Assist.
2. Open **File → Open example → Gabled Cottage** and select **Roof profile** in **Parts**. Ask *Give the roof a warmer, lighter finish. Keep the ridge, pitch and every linked section consistent.*
3. Click **Preview proposal**. Check what would be sent. **Show full request** shows the exact text. **Send to Codex** uses your Codex allowance.
4. Review the proposal as usual. **Refine** asks Codex again and shows you the new request first. Check **Send two preview angles with refinement** to let Codex see the design from two sides.

![Assist with Codex selected and the cottage roof as its scope](examples/Connect%20Codex.png)

**What Codex receives.** Your request, a summary of the project, the notes, and an image if you chose one. For a selection of up to 512 cells, it can include the exact blocks. A refinement also sends the plan and its findings. Each request runs in a temporary, read-only Codex session without files, commands or other tools. If Codex does not confirm this, Strata stops before it sends anything.

**Let Codex inspect geometry and test drafts for this request** is off at first. When you check it, Codex can ask Strata up to eight questions about the whole project, for example about blocks, routes and support. The answers can include coordinates and the surveyed site. Codex can never apply or save anything.

**Your account.** Codex keeps the sign-in. Strata remembers the account only until it closes and checks it again before each request. **Disconnect** makes Strata forget it and leaves Codex signed in.

### If Codex does not connect

- **Codex was not found:** install the Codex CLI, or set `STRATA_CODEX_BIN` to the full path of its program.
- **Codex needs a writable profile:** check that you can write to the Codex folder. That is `CODEX_HOME`, normally `~/.codex`, or `%USERPROFILE%\.codex` on Windows.
- **Strata asks for ChatGPT sign-in:** sign in to Codex with ChatGPT and connect again. Other apps that use the same Codex are affected too.
- **The account or workspace changed:** connect again and check the name before you send.
- **Codex could not isolate the session, or does not support the startup options:** update Codex and try again.
- **A usage limit:** check your ChatGPT plan or wait.

You can select and copy the message under the button.

## Measure revision time

The [paired trial](trials/assist.html) is a page with a timer. It compares changing a build by hand with using Assist. Start each run from the same original project and export the records before you close the page. [Automated tests](tests/assisttrials.js) check the target counts and the timer. Nobody has recorded times with real builders yet.
