"use strict";

// Drive a real subprocess. Each exchange must produce exactly one JSON line on
// stdout, including after malformed requests, oversized lines and notifications.
// Usage: node tests/assistmcp.js [path/to/strata]
const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const {spawnSync} = require("node:child_process");
const {binary, env, modern, session} = require("./mcpclient");

async function checks(dir) {
  const input = path.join(dir, "source.strata");
  const output = path.join(dir, "reviewed copy.strata");
  const original = fs.readFileSync(path.join(__dirname, "../examples/Gabled Cottage.strata"));
  fs.writeFileSync(input, original);
  for (const args of [[input, "--output", input], ["--output", output + ".txt"], [input, "extra"]]) {
    const p = spawnSync(binary, ["--mcp", ...args], {env, input: "", timeout: 5000});
    assert.equal(p.status, 1, p.stderr?.toString());
    assert.equal(p.stdout.length, 0);
  }
  await session([input, "--output", output], async ({rpc, send, tool}) => {
    assert.equal((await send("{broken")).error.code, -32700);
    assert.equal((await send("x".repeat(1024 * 1024 + 128))).error.code, -32600);
    await rpc("bogus", {}, -32601);
    await rpc("tools/call", {name: "shell"}, -32602);
    const {tools} = await rpc("tools/list");
    assert.deepEqual(tools.map(t => t.name).sort(), [
      "apply_proposal", "batch", "check_build", "describe_step", "generate_structure", "inspect_project",
      "lookup_blocks", "modify_component", "preview_changes", "query_selection", "read_region",
      "render_view", "trace_route"
    ]);
    for (const t of tools) {
      assert.equal(t.inputSchema.type, "object");
      assert.equal(t.inputSchema.additionalProperties, false);
    }
    const before = await tool("inspect_project");
    assert.equal(before.blocks, 273);
    assert.equal(before.parts[0].copies, 8);
    assert(before.output_enabled);
    await tool("query_selection", {part: "missing"}, true);
    await tool("query_selection", {area: [[0, 1.5, 0], [1, 2, 3]]}, true);
    await tool("query_selection", {part: "Roof profile", area: before.bounds}, true);
    const selected = await tool("query_selection", {part: "Roof profile"});
    assert.deepEqual(selected.selection, before.parts[0].area);
    const edit = {op: "replace", from: "spruce_stairs", to: "oak_stairs", linked: true};
    const stale = await tool("modify_component", edit);
    await tool("query_selection", {area: before.bounds});
    await tool("preview_changes", {proposal_id: stale.proposal_id}, true);
    await tool("query_selection", {part: before.parts[0].uid});
    const {proposal_id} = await tool("modify_component", edit);
    const apply = {proposal_id, approve: true};
    await tool("preview_changes", {proposal_id, queries: [{tool: "read_region", part: "missing"}]}, true);
    await tool("apply_proposal", apply, true);
    await tool("preview_changes", {proposal_id, steps: [edit]}, true);
    const preview = await tool("preview_changes", {proposal_id});
    assert.equal(preview.report.replaced, 54);
    assert.deepEqual(preview.plan.steps[0].area, selected.selection);
    assert(preview.samples.some(s => s.after.includes("oak_stairs")));
    await tool("render_view", {proposal_id, quarter_turns: 1});
    const scoped = await tool("check_build", {proposal_id, part: "Roof profile"});
    assert.deepEqual(scoped.area, selected.selection);
    assert.equal(scoped.materials["minecraft:oak_stairs"], 6);
    await tool("apply_proposal", {proposal_id, approve: "true"}, true);
    await tool("apply_proposal", {proposal_id, approve: false}, true);
    await tool("apply_proposal", {...apply, output: input}, true);
    await tool("apply_proposal", {...apply, proposal_id: stale.proposal_id}, true);
    assert(!fs.existsSync(output));
    assert((await tool("apply_proposal", apply)).saved);
    await tool("apply_proposal", apply, true);
    assert.equal((await tool("inspect_project")).output_enabled, false);
  });
  assert.deepEqual(fs.readFileSync(input), original);
  assert(!fs.readFileSync(output).equals(original));
  await session([output], async ({tool}) => {
    const copy = await tool("inspect_project");
    assert.equal(copy.blocks, 273);
    assert.equal(copy.materials["minecraft:oak_stairs"], 54);
    assert.equal(copy.output_enabled, false);
  });

  const area = [[0, 0, 0], [6, 0, 4]];
  const floor = {kind: "floor", material: "stone", area};
  await session([], async ({tool, rpc}) => {
    await rpc("tools/list");
    assert.equal((await tool("inspect_project")).blocks, 0);
    assert.equal((await tool("query_selection")).occupied, 0);
    await tool("generate_structure", {...floor, seed: -1}, true);
    await tool("generate_structure", {...floor, kind: "command"}, true);
    await tool("preview_changes", {steps: [{op: "generate", ...floor, file: output}]}, true);
    await tool("preview_changes", {steps: []}, true);
    await tool("preview_changes", {}, true);
    const first = await tool("generate_structure", floor);
    const newPart = (await tool("inspect_project", {proposal_id:first.proposal_id})).parts[0];
    const next = await tool("modify_component", {proposal_id: first.proposal_id,
      op: "replace", from: "stone", to: "bricks", part:newPart.uid});
    const {proposal_id} = next;
    assert.notEqual(proposal_id, first.proposal_id);
    await tool("preview_changes", {proposal_id: first.proposal_id}, true);
    const review = await tool("preview_changes", {proposal_id});
    assert.equal(review.plan.steps.length, 2);
    assert.equal(review.report.added, 35);
    assert.equal((await tool("inspect_project", {proposal_id})).blocks, 35);
    const route = await tool("trace_route", {proposal_id, area, start: [0,1,0], finish: [6,1,4]});
    assert.equal(route.reachable, true);
    assert.equal(route.horizontal, 10);
    assert.deepEqual(route.path.at(-1), [6, 1, 4]);
    await tool("apply_proposal", {proposal_id, approve: true}, true);
    assert.equal((await tool("inspect_project")).blocks, 0);
  }, modern);

  await session([path.join(__dirname, "../trials/waterfront.strata")], async ({tool}) => {
    const access = {area: [[2,0,2], [8,6,11]], start: [5,1,2], finish: [4,5,8]};
    const open = await tool("trace_route", access);
    assert.equal(open.reachable, true);
    assert.equal(open.vertical, 4);
    const closed = await tool("trace_route", {...access, doors: false});
    assert.equal(closed.reachable, false);
    assert.deepEqual(closed.obstacle, [5,1,5]);
  });

  // The target did not exist at startup. A second writer claims it during review.
  const race = path.join(dir, "claimed.strata");
  await session(["--output", race], async ({tool}) => {
    const {proposal_id} = await tool("preview_changes", {steps: [{op: "generate", ...floor}]});
    fs.writeFileSync(race, "keep this file", {flag: "wx"});
    await tool("apply_proposal", {proposal_id, approve: true}, true);
    assert.equal(fs.readFileSync(race, "utf8"), "keep this file");
    assert.equal((await tool("inspect_project")).blocks, 0);
  });
  assert.equal(fs.readdirSync(dir).length, 3, "unexpected output or abandoned temporary file");

  const castle = path.join(dir, "Castle.strata");
  const footprint = [[-15, 64, -13], [15, 82, 13]];
  let draft;
  await session(["--output", castle], async ({tool}) => {
    await tool("query_selection", {area: footprint});
    const {proposal_id} = await tool("generate_structure", {
      kind: "castle", style: "gothic", name: "Ravenhill", seed: 853, variant: 1
    });
    const preview = await tool("preview_changes", {proposal_id});
    draft = await tool("inspect_project", {proposal_id});
    assert.deepEqual(draft.bounds, footprint);
    assert(draft.blocks > 1000);
    assert.equal(preview.report.added, draft.blocks);
    assert(draft.parts.some(p => p.copies === 3), "linked corner towers");
    const pictures = [];
    for (const quarter_turns of [0, 1, 2]) {
      const {area, bytes} = await tool("render_view", {proposal_id, quarter_turns});
      assert.deepEqual(area, footprint);
      assert(!pictures.some(previous => previous.equals(bytes)), "distinct castle views");
      pictures.push(bytes);
      fs.writeFileSync(path.join(dir, "castle-" + quarter_turns + ".png"), bytes);
    }
    assert(!fs.existsSync(castle));
    await tool("apply_proposal", {proposal_id, approve: true});
  }, modern);
  await session([castle], async ({tool}) => {
    const reopened = await tool("inspect_project");
    for (const key of ["blocks", "parts", "materials", "bounds"])
      assert.deepEqual(reopened[key], draft[key], "reopened castle " + key);
    const tower = reopened.parts.find(p => p.copies === 3);
    const selected = await tool("query_selection", {part: tower.uid});
    assert.deepEqual(selected.scope, tower.area);
    assert(selected.occupied > 0 && selected.occupied < reopened.blocks);
  });
}

const dir = fs.mkdtempSync(path.join(os.tmpdir(), "strata-mcp-"));
checks(dir).finally(() => fs.rmSync(dir, {recursive: true, force: true})).catch(error => {
  console.error(error);
  process.exitCode = 1;
});
