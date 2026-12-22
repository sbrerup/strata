"use strict";

// Real headless processes. Exercise one-shot commands, durable review receipts
// and multi-turn tool calls without a provider, login, display or network.
// Usage: node tests/assistagent.js [path/to/strata]
const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const {spawn,spawnSync} = require("node:child_process");
const {once} = require("node:events");
const {binary, env, modern, session} = require("./mcpclient");
const example = name => path.join(__dirname, "../examples", name);
const cottage = example("Gabled Cottage.strata");
const walk = example("Lantern Walk.plan.json");
const roof = {part:"Roof profile"};
const roofChecks = require("../trials/oak-roof.checks.json");
const replace = {op:"replace",...roof,from:"spruce_stairs",to:"oak_stairs",linked:true};
const point = (block, ...points) => ({op:"draw",block,points});
const box = (block, a, b) => ({op:"draw",block,area:[a,b]});
const json = JSON.stringify;
const size = value => Buffer.byteLength(json(value));
const dir = fs.mkdtempSync(path.join(os.tmpdir(),"strata-agent-"));
const output = name => path.join(dir,name);

function agent(args, {error} = {}) {
  const cmd = ["--agent", ...args.map(a => typeof a === "string" ? a : json(a))];
  const proc = spawnSync(binary, cmd, {env,encoding:"utf8",timeout:10000});
  return verify(proc,cmd,error);
}
async function pipe(args, input, error) {
  const cmd = ["--agent", ...args, "-"];
  const child = spawn(binary,cmd,{env,timeout:10000});
  const done = once(child, "close");
  let stdout = "", stderr = "";
  child.stdout.setEncoding("utf8").on("data", chunk => stdout += chunk);
  child.stderr.setEncoding("utf8").on("data", chunk => stderr += chunk);
  child.stdin.end(input);
  const [status] = await done;
  return verify({status,stdout,stderr},cmd,error);
}
function verify(proc,cmd,error) {
  assert.equal(proc.status, error ? 1 : 0, cmd.slice(0,3).join(" ") + " " + proc.stderr.slice(0,400));
  if (error) {
    assert.equal(proc.stdout, "");
    assert.match(JSON.parse(proc.stderr.trim().split("\n").at(-1)).error, error);
    return;
  }
  assert.equal(proc.stdout.trim().split("\n").length, 1, "one JSON record");
  return JSON.parse(proc.stdout);
}
async function cli() {
  if (process.platform === "win32") {
    // PowerShell waits only for console programs. A library can ask for a windowed one.
    const program = fs.readFileSync(binary);
    assert.equal(program.readUInt16LE(program.readUInt32LE(0x3c) + 0x5c),3,"console program");
    // Windows PowerShell passes {"summary":true} like this.
    const failed = spawnSync(binary,["--agent","inspect_project","{summary:true}"],{env,encoding:"utf8"});
    assert.match(failed.stderr,/PowerShell removes double quotes/);
  }
  const help = agent([]);
  assert(size(help) < 1400);
  const top = spawnSync(binary, ["--help","render_view","draw"], {env,encoding:"utf8",timeout:10000});
  assert.deepEqual(verify(top,["--help"]),agent(["help","render_view","draw"]));
  assert.match(agent(["help","editor"]).pick,/view_id/);
  assert(help.tools.includes("read_region") && !help.tools.includes("apply_proposal"));
  assert(help.operations.includes("pattern"));
  assert(agent(["help","draw"]).required.includes("block"));
  assert(size(agent(["help","preview_changes"])) < 2000);
  assert.match(agent(["help","generate"]).description,/castle 13x8x13\/31x19x27/);
  assert.deepEqual(agent(["help","radial"]).properties.count.enum,[2,4]);
  assert.equal(agent(["help","mix"]).properties.palette.maxItems,9);
  assert.equal(agent([cottage,"ask","Replace all spruce stairs with oak stairs"]).report.replaced,54);
  agent([cottage,"ask","Replace all spruce stairs in the unknown hall with oak stairs"],{error:/Select/});
  assert.equal(agent([cottage]).blocks, 273);
  assert.equal((await pipe([cottage,"read_region"],json(roof))).occupied,7);
  assert.equal((await pipe([cottage]," ".repeat(600000)+json({steps:[replace]}))).report.replaced,54);
  // Windows PowerShell saves redirected output as UTF-16.
  fs.writeFileSync(output("utf16.json"),"\uFEFF" + json({steps:[replace]}),"utf16le");
  assert.equal(agent([cottage,"@" + output("utf16.json")]).report.replaced,54);
  fs.unlinkSync(output("utf16.json"));
  await pipe([],"[".repeat(1024*1024+1),/MiB/);
  await pipe(["lookup_blocks"],"{",/Invalid JSON/);
  agent(["lookup_blocks","[]"], {error:/object/});
  agent(["--bad-flag"], {error:/option/});
  agent(["render_view"], {error:/png/});
  agent([cottage,"read_region",{pixels:[[10,20]],view_id:"fake"}],{error:/Unexpected/});
  agent([cottage,"render_view",{viewport:true},"--png",output("private.png")],{error:/Unexpected/});
  agent(["inspect_project","--png",output("unused.png")], {error:/preview/});
  agent(["inspect_project",{proposal_id:"a"}], {error:/--draft/});
  agent(["draw",point("stone",[0,0,0])], {error:/already specifies/});
  assert.equal(agent(["draw",{block:"stone",points:[[0,0,0]]}]).report.added, 1);
  const local = agent([cottage,"ask","Lighten the whole Roof profile"]);
  assert.equal(local.report.replaced,54);
  const guarded = agent([cottage,local.plan,"--checks",roofChecks]);
  assert.equal(guarded.review_token,local.review_token);
  assert.deepEqual(guarded.results,roofChecks.queries.map(()=>({verified:true})));
  const wrongCount = structuredClone(roofChecks);
  wrongCount.queries[2].expect.total = 28;
  const blocked = output("guarded.strata");
  agent([cottage,local.plan,"--approve",local.review_token,"--output",blocked,"--checks",wrongCount],
        {error:/queries\[2\].*Expected total = 28, got 27/});
  assert(!fs.existsSync(blocked));
  assert.equal(local.options.length,2);
  assert.equal(agent([cottage,local.plan]).review_token, local.review_token);
  const replay = {...local,report:{added:9999}};
  assert.equal(agent([cottage,replay]).review_token,local.review_token);
  const revised = agent([cottage,"--draft",replay,"ask","Use birch instead"]);
  assert.equal(revised.report.requiredItems["minecraft:birch_stairs"],54);
  assert.equal(revised.plan.steps.length,1);
  const west = {...replace,from:"spruce_stairs[facing=west,half=bottom]"};
  const half = agent([cottage,{steps:[west]}]);
  assert.equal(half.report.replaced,27);
  const refine = agent([cottage,"--draft",half,"ask","Use birch instead"]);
  assert.equal(refine.report.replaced,27);
  assert.equal(refine.plan.steps[0].from,west.from);
  assert.equal(refine.plan.steps[0].to,"birch_stairs");
  const append = agent([cottage,"--draft",half,"ask",
                        "Replace oak stairs with birch stairs in the roof source only"]);
  assert.equal(append.plan.steps.length,2);
  assert.equal(append.report.milestones[1].source,3);
  assert.equal(append.report.milestones[1].linked,0);
  for (const from of ["command_block[facing=west]","spruce_stairs[half=top]",
                      "spruce_stairs[facing=up]","spruce_stairs[facing=east,facing=west]"])
    agent([cottage,{steps:[{...west,from}]}],{error:/Step 1/});
  const question = agent([cottage,"--draft",revised,"ask","Check the roof"]);
  assert.equal(question.materials["minecraft:birch_stairs"],6);
  assert(question.inspection && !question.review_token);
  const longer = agent([cottage,"--draft",revised,"draw",{block:"glass",points:[[-1,0,0]]}]);
  assert.equal(longer.plan.steps.length,2);
  assert.equal(longer.report.added,1);
  assert.equal(longer.report.replaced,54);
  assert.equal(agent([cottage,longer.plan]).review_token,longer.review_token);
  const png = output("walk.png");
  const args = ["@" + walk];
  const preview = agent([...args,"--png",png]);
  assert.match(preview.review_token,/^[0-9a-f]{32}$/);
  assert(!("proposal_id" in preview || "png_base64" in preview));
  assert.equal(preview.report.blocks,723);
  assert.equal(preview.report.issues,0);
  assert.equal(preview.report.milestones.at(-1).horizontal,20);
  assert.equal(preview.report.milestones.at(-1).reachable,true);
  assert.equal(fs.readFileSync(png).subarray(0,8).toString("hex"),"89504e470d0a1a0a");
  assert.deepEqual([preview.view.width,preview.view.height],[840,640]);
  agent([...args,"--png",png], {error:/new .png/});
  const inspect = ["read_region",{part:"Lantern arch"}];
  const draft = agent([...inspect,"--draft",...args]);
  assert.equal(draft.occupied,18);
  assert.equal(draft.layers[3][0],"BC.D.EB"); // Map codes follow first encounter.
  const second = agent(["preview_changes",{...preview.plan,sample_limit:0}]);
  assert.equal(second.review_token,preview.review_token,"replayed generator IDs must not change receipts");
  assert.deepEqual(second.samples,[]);
  const target = output("reviewed.strata");
  const approve = ["--approve",preview.review_token,"--output",target];
  agent([...args,"--output",target], {error:/--approve/});
  agent([...args,"--approve","bad","--output",target], {error:/mismatch/});
  const changed = structuredClone(preview.plan);
  changed.steps[1].seed++;
  agent([changed,...approve], {error:/mismatch/});
  agent(["inspect_project",...approve], {error:/repeat a preview/});
  assert(!fs.existsSync(target));
  assert.equal(agent([...args,...approve]).blocks,723);
  const bytes = fs.readFileSync(target);
  agent([...args,...approve], {error:/new .strata/});
  assert.deepEqual(fs.readFileSync(target),bytes);
  assert.deepEqual(agent([target,...inspect]),draft);
  assert.equal(agent([target,"read_region",{part:"Lantern arch",copies:true}]).total,4);
  assert.equal(agent([target,"check"]).issues,0);
  const built = agent(["diff",target]);
  assert(!built.same_design && built.partsChanged && built.partIdsChanged);
  assert.equal(built.added,723);
  assert.equal(built.samples.length,8);
  assert.equal(built.transitions.reduce((n,t) => n+t.count,0),723);
  const saved = agent(["--draft","@"+walk,"diff",target]);
  assert(saved.same_design && !saved.partsChanged && saved.partIdsChanged && !saved.metadataChanged);
  assert.equal(agent([target,"inspect_project",{summary:true}]).title,"Lantern Walk");
  assert.deepEqual(saved.transitions,[]);
  assert(!agent([target,"diff",target]).partIdsChanged);
  agent(["--editor","diff",target],{error:/file comparison/});
  agent(["diff",target,"--output",output("unexpected.strata")],{error:/file comparison/});
  agent(["diff"],{error:/file comparison/});
  // Same editable plan and same touched blocks, different project bytes.
  const note = {steps:[point("glass",[-27,99,-31])]};
  const token = agent([cottage,note]).review_token;
  const wrong = output("wrong.strata");
  agent([target,note,"--approve",token,"--output",wrong], {error:/mismatch/});
  assert(!fs.existsSync(wrong));
  const empty = agent([{steps:[point("stone",[0,0,0])]}]);
  assert.notEqual(empty.review_token,token);
  assert.deepEqual(fs.readdirSync(dir).sort(),["reviewed.strata","walk.png"]);
}

async function imports() {
  const prompt = "Replace all spruce stairs with oak stairs";
  const receipts = new Set();
  for (const ext of ["bp","litematic"]) {
    const source = example("Gabled Cottage." + ext);
    const bytes = fs.readFileSync(source);
    const copy = output("converted-" + ext + ".strata");
    const initial = agent([source,"inspect_project",{summary:true}]);
    assert.equal(initial.blocks,273);
    assert.deepEqual(initial.parts,[]); // No invented part links in a flat export.
    const proposal = agent([source,"ask",prompt]);
    assert.deepEqual([proposal.report.replaced,proposal.report.issues],[54,0]);
    receipts.add(proposal.review_token);
    const command = [source,proposal.plan,"--approve",proposal.review_token,"--output"];
    agent([...command,output("game." + ext)],{error:/new .strata/});
    agent([...command,copy]);
    assert.equal(agent([copy,"read_region",{block:"oak_stairs",limit:1}]).total,54);
    assert.equal(agent([copy,"check",{summary:true}]).checked,273);
    await session(["--compact",source],async ({tool}) => {
      assert.deepEqual(await tool("inspect_project",{summary:true}),initial);
      const draft = await tool("preview_changes",proposal.plan);
      assert.deepEqual(draft.report,proposal.report);
      assert.equal((await tool("read_region",{block:"spruce_stairs",limit:1})).total,54);
    });
    assert.deepEqual(fs.readFileSync(source),bytes);
  }
  assert.equal(receipts.size,2,"receipts include the actual source bytes");
}

// The quickstart uses assertions instead of returning full grids. Verify the
// checks, receipt and image against an independent, more detailed inspection.
function quickstart(inputs, name, views, count, detailed) {
  const png = output(name+"-verified.png");
  const checks = "@"+path.join(__dirname,"../trials",name+".verify.json");
  const compact = agent([...inputs,"preview_changes",{...views,summary:true},
                         "--checks",checks,"--png",png]);
  assert.deepEqual(compact.results,Array(count).fill({verified:true}));
  assert(size(compact.results) < size(detailed.results)/20);
  assert.equal(compact.review_token,detailed.review_token);
  assert.deepEqual(compact.report,detailed.report);
  assert.deepEqual(fs.readFileSync(png),fs.readFileSync(detailed.png));
}

// The imported mill has no part metadata. Verify all cells, including quartz
// and the flag outside the changed plane, before approval and after reopening.
function mill() {
  const source = example("Briarwind Mill.litematic");
  const plan = JSON.parse(fs.readFileSync(example("Blue Sails.plan.json")));
  const checks = require("../trials/blue-sails.checks.json");
  const bytes = fs.readFileSync(source);
  const preview = agent([source,{...plan,views:["south"],compare:true,...checks},
                         "--png",output("sails.png")]);
  quickstart([source,"--draft",plan],"blue-sails",{views:["south"],compare:true},7,preview);
  const picks = {views:["south"],compare:true,pixels:[[709,288],[184,288],[1,1]]};
  const inspect = [source,"--draft",plan,"render_view",picks];
  const hits = agent(inspect);
  assert.deepEqual(hits.area,preview.view.area);
  assert.deepEqual(hits.cells.map(c=>c.pixel),picks.pixels);
  assert.deepEqual(hits.cells.map(c=>c.panel),["draft","original","original"]);
  assert.deepEqual(hits.cells.map(c=>c.at),[[-7,9,6],[-7,9,6],undefined]);
  assert.deepEqual(hits.cells.map(c=>c.state),["light_blue_wool","white_wool",undefined]);
  assert.deepEqual(hits.cells[0].normal,[0,0,1]);
  assert(!("png" in hits || "png_base64" in hits));
  agent([...inspect,"--png",output("unused.png")],{error:/Omit --png/});
  const [diff,quartz,flag,,route,check,index] = preview.results;
  assert.deepEqual(preview.view.area,index.bounds);
  assert.deepEqual([index.blocks,check.checked,check.issues],[9869,9869,0]);
  assert.deepEqual(diff.transitions,[{before:"white_wool",after:"light_blue_wool",count:75}]);
  assert.deepEqual([quartz.total,flag.total],[21,4]);
  assert.deepEqual([route.reachable,route.horizontal,route.vertical,route.uncertain],[true,13,5,0]);
  assert(preview.report.milestones.every(m=>m.skipped===0 && m.source>0));
  const queries = [0,10,20,30].map(y => ({
    tool:"read_region", area:[[-22,y,-17],[23,Math.min(35,y+9),17]]
  }));
  queries.push(checks.queries[1],checks.queries[2],checks.queries[4]);
  const grid = args => {
    const {results} = agent([...args,"batch",{queries}]);
    assert.deepEqual(results.slice(4),[quartz,flag,route]);
    return results.slice(0,4).flatMap(({palette,layers,key}) =>
      [...layers.flat().join("")].map(c => palette[key.indexOf(c)] || "air"));
  };
  const before = grid([source]);
  assert.equal(before.length,57960);
  assert.equal(before.filter(b => b==="white_wool").length,75);
  const after = before.map(b => b==="white_wool" ? "light_blue_wool" : b);
  assert.deepEqual(grid([source,"--draft",plan]),after);
  const copy = output("mill.strata");
  agent([source,plan,"--approve",preview.review_token,"--output",copy]);
  assert.deepEqual(grid([copy]),after);
  const actual = agent([source,"diff",copy]);
  assert.deepEqual(actual.transitions,diff.transitions);
  assert.deepEqual([actual.same_design,actual.replaced,actual.added,actual.removed],[false,75,0,0]);
  const replay = agent([source,"--draft",plan,"diff",copy]);
  assert(replay.same_design && !replay.metadataChanged && !replay.partIdsChanged);
  assert(size(replay) < 300);
  assert.deepEqual(fs.readFileSync(source),bytes);
}

// Replay the design an independent agent made using only Strata and its skill.
// Check geometry directly as well as asking the native route and link inspectors.
function court() {
  const plan = example("Four Lanterns Court.plan.json");
  const checks = path.join(__dirname, "../trials/four-lanterns.checks.json");
  const topics = agent(["help","draw","pattern","radial","render_view","route"]);
  assert.equal(topics.draw.fields.points,"[xyz]");
  assert.deepEqual(topics.pattern.required,["origin","palette","layers"]);
  assert.match(topics.render_view.fields.views,/south/);
  const design = JSON.parse(fs.readFileSync(plan));
  const palette = [...new Set(design.steps.flatMap(step => step.palette || []))];
  const options = agent(["blocks",...palette]).results;
  assert.equal(options.length,palette.length);
  assert(options.every(o => o.draw && !o.error));
  const preview = agent([design]);
  assert.equal(preview.report.added,873);
  const question = agent(["--draft","@"+plan,"ask","Check the Lantern arch"]);
  assert(question.inspection && question.checked===121 && !question.review_token);
  const selection = agent(["--draft","@"+plan,"ask","Check the selection"]);
  agent([cottage,"ask","Check the selection"],{error:/Select a region/});
  const revised = agent(["--draft","@"+plan,"ask",
                         "Replace dark oak log with spruce log in the Lantern arch and all copies"]);
  assert.deepEqual(revised.plan.steps.slice(0,5),design.steps);
  const swap = revised.report.milestones.at(-1);
  assert.deepEqual([swap.source,swap.linked,swap.skipped],[28,84,0]);
  assert.equal(revised.report.blocks,873);
  const keystone = {...point("oxidized_cut_copper",[0,69,-8]),part:"Lantern arch",overwrite:true};
  const court = example("Four Lanterns Court.strata");
  for (const ext of ["bp","litematic"]) {
    const flattened = agent([court,"diff",example("Four Lanterns Court."+ext)]);
    assert.deepEqual([flattened.before_blocks,flattened.after_blocks,flattened.added,flattened.removed,
                      flattened.replaced,flattened.changedIntent,flattened.objectsChanged],[873,873,0,0,0,0,false]);
    assert(!flattened.same_design && flattened.partsChanged);
  }
  const [turned] = agent([court,"read_region",{points:[[7,68,-3]]}]).cells;
  assert.equal(turned.state,"dark_oak_log[axis=z]");
  assert.equal(turned.link.source_state,"dark_oak_log[axis=x]");
  assert.equal(turned.link.turns,1);
  assert.deepEqual(turned.link.source_at,[-3,68,-7]);
  const initial = agent([court,{steps:[keystone]}]);
  assert.equal(initial.report.replaced,1);
  const propagated = agent([court,"--draft",initial,"ask","Include all copies"]);
  const update = propagated.report.milestones[0];
  assert.deepEqual([update.source,update.linked,update.skipped],[1,3,0]);
  const audit = agent([court,"--draft",propagated,"read_region",{copies:true,part:keystone.part,verify:true}]);
  assert.equal(audit.pending_updates,0);
  const changes = agent([court,"--draft",propagated,"read_region",{changes:true}]);
  assert.deepEqual(changes.cells.map(c=>c.at).sort(),[[-8,69,0],[0,69,-8],[0,69,8],[8,69,0]].sort());
  const {results} = agent(["--draft","@"+plan,"batch","@"+checks]);
  const image = output("courtyard.png");
  const combined = agent(["--draft","@"+plan,"preview_changes",{views:[0,"south"]},
                          "--checks","@"+checks,"--png",image]);
  quickstart(["--draft","@"+plan],"four-lanterns",{views:[0,"south"]},11,combined);
  const wrongPaving = structuredClone(design);
  wrongPaving.steps[0].block = "stone_bricks";
  agent([wrongPaving,"--checks",require("../trials/four-lanterns.verify.json")],
        {error:/Expected total = 289, got 0/});
  assert.deepEqual(combined.results,results);
  assert.deepEqual(combined.view.views,[0,"south"]);
  assert.equal(combined.review_token,preview.review_token);
  assert.equal(path.normalize(combined.png),image);
  assert(fs.statSync(image).size>1000);
  agent(["@"+plan,"--checks",{"queries":[{"tool":"apply_proposal"}]}],{error:/tool/});
  agent(["@"+plan,"--checks","@"+plan],{error:/only queries/});
  agent(["check_build","--checks","@"+checks],{error:/with a preview/});
  const [project,inspection,links,edits] = results;
  assert.deepEqual(selection.area,project.selection);
  assert(selection.checked < inspection.checked);
  assert.deepEqual([project.blocks, inspection.checked, inspection.issues],[873,873,0]);
  assert(!inspection.inventory && !project.pending_proposal_id);
  assert.equal(links.total,3);
  assert.equal(links.pending_updates,0);
  assert.deepEqual(links.copies.map(c => c.turns),[1,2,3]);
  assert.equal(edits.total,873);
  assert(!edits.transitions_truncated && edits.transitions.length>16);
  assert.equal(edits.transitions.reduce((n,t) => n+t.count,0),873);
  const routes = results.slice(4,8);
  assert.equal(new Set(routes.map(r => json(r.start))).size,4);
  for (const r of routes) {
    assert(r.reachable && !r.uncertain && !r.vertical && r.horizontal===16);
    assert.deepEqual(r.path[8],[0,64,0]);
  }
  const {palette:states,layers,key} = results[8];
  const cell = (x,y,z) => states[key.indexOf(layers[y][z][x])];
  let lights = 0;
  for (let x=0;x<17;++x) for (let z=0;z<17;++z) {
    assert.equal(cell(x,0,z),"stone");
    for (let y=1;y<9;++y) {
      if ((x===8 || z===8) && y<=5) assert.equal(cell(x,y,z),undefined);
      if (cell(x,y,z)==="lantern[hanging=true]") {
        assert.match(cell(x,y+1,z),/^dark_oak_log/);
        lights++;
      }
    }
  }
  assert.equal(lights,16);
  const wrongRows=structuredClone(design);
  wrongRows.steps[1].layers[3].pop();
  agent([wrongRows], {error:/Step 2.*layer 4.*3 rows/i});
  const shortRow=structuredClone(design);
  shortRow.steps[1].layers[2][1]="...";
  agent([shortRow], {error:/Step 2.*layer 3.*row 2.*9/i});
}

async function discovery() {
  // Strata is closed, as far as these commands can see.
  agent(["--editor","inspect_project"],{error:/Let agents connect/});
  agent(["--editor",cottage,"inspect_project"],{error:/cannot use a project path/});
  agent(["--editor","inspect_project","--output",output("live.strata")],{error:/cannot use/});
  await session(["--compact","--editor"],async ({rpc,tool}) => {
    const {tools} = await rpc("tools/list");
    assert(tools.some(t=>t.name==="inspect_project") && !tools.some(t=>t.name==="apply_proposal"));
    assert.match(await tool("read_region",{points:[[0,0,0]]},true),/Start with inspect_project/);
    assert.match(await tool("preview_changes",{steps:[point("stone",[0,0,0])]},true),/Start with inspect_project/);
    assert.match(await tool("inspect_project",{summary:true},true),/Let agents connect/);
    await rpc("tools/call",{name:"apply_proposal",arguments:{}},-32602);
  });
  await session(["--compact",cottage], async ({rpc,tool}) => {
    const {tools} = await rpc("tools/list");
    assert(size(tools) < 7400);
    assert(!tools.some(t => ["modify_component","apply_proposal"].includes(t.name)));
    const steps = tools.find(t => t.name === "preview_changes").inputSchema.properties.steps;
    for (const op of steps.items.properties.op.enum) {
      const schema = await tool("describe_step",{op});
      assert.equal(schema.additionalProperties,false);
      assert(schema.required.includes("op") && schema.description.length > 10);
    }
    const compact = await tool("inspect_project",{summary:true});
    assert(size(compact) < 300);
    assert.equal(compact.parts[0].copies,8);
    await rpc("tools/call",{name:"modify_component",arguments:replace},-32602);
    const stairs = await tool("lookup_blocks",{query:"Oak stairs"});
    const multi = await tool("lookup_blocks",{queries:["Oak stairs","oak_stairs[facing=down]","lantern[hanging=true]","air","marine"]});
    assert.deepEqual(multi.results[0],stairs);
    assert.equal(multi.results[1].valid_state,false);
    assert.match(multi.results[1].error,/facing/);
    assert(multi.results[2].valid_state && multi.results[3].draw && multi.results[4].total>1);
    for(const bad of [{},{query:"stone",queries:["air"]},{queries:[]},{queries:Array(33).fill("a")},{queries:[1]}])
      await tool("lookup_blocks",bad,true);
    assert(stairs.draw && stairs.material && stairs.states.facing.includes("west"));
    const search = await tool("lookup_blocks",{query:"stairs",limit:2});
    const page = await tool("lookup_blocks",{query:"stairs",limit:2,offset:search.next_offset});
    assert.equal(new Set([...search.matches,...page.matches]).size,4);
    assert.equal((await tool("lookup_blocks",{query:"command_block"})).draw,false);
    const chest = await tool("lookup_blocks",{query:"chest[facing=west]"});
    assert(!chest.draw && chest.valid_state);
    const palette = ["waxed_copper_block","oxidized_copper","quartz_pillar[axis=x]",
                     "waxed_weathered_copper_lantern[hanging=true]","iron_chain[axis=y]",
                     "red_candle[candles=4]","potted_azalea_bush","tinted_glass","copper_grate"];
    const decor = await tool("lookup_blocks",{queries:palette});
    assert(decor.results.every(r=>r.draw && r.valid_state !== false));
    const blocked = await tool("lookup_blocks",{queries:["chest","command_block","repeating_command_block",
      "structure_block","barrier","jigsaw","spawner","crafter","water","lava","fire","redstone_wire"]});
    assert(blocked.results.every(r=>r.id && !r.material && !r.draw));
    const p = await tool("preview_changes",{steps:[replace]});
    assert(size(p) < 1400);
    assert.equal(p.report.replaced,54);
    const proposal_id=p.proposal_id;
    const batch = queries => tool("batch",{proposal_id,queries});
    const combined = await batch([{tool:"inspect_project",summary:true},{tool:"read_region",...roof},
                                  {tool:"check_build",summary:true},{tool:"lookup_blocks",query:"oak stairs"}]);
    assert.equal(combined.results[0].pending_proposal_id,proposal_id);
    assert(combined.results[1].palette[0].startsWith("oak_stairs"));
    assert.deepEqual(combined.results[2].findings,[]);
    assert.deepEqual(combined.results[3], stairs);
    const queries = [{tool:"inspect_project",summary:true},{tool:"read_region",...roof},
                     {tool:"check_build",summary:true},{tool:"lookup_blocks",query:"oak stairs"}];
    assert.deepEqual((await tool("preview_changes",{proposal_id,queries})).results,combined.results);
    const verified = await batch(roofChecks.queries);
    assert.deepEqual(verified.results,roofChecks.queries.map(()=>({verified:true})));
    const raw = await batch(roofChecks.queries.map(({expect,...request}) => request));
    assert(size(verified)*20 < size(raw));
    const mix = await batch([{tool:"check_build",expect:{findings:[],area:[[0,0,0],[6,8,8]]}},
                             {tool:"inspect_project",summary:true}]);
    assert.deepEqual(mix.results[0],{verified:true});
    assert.deepEqual(mix.results[1],combined.results[0]);
    for (const expect of [false,null,{},[],{checked:"273"},{absent:null},{findings:[0]}])
      assert.match(await tool("batch",{proposal_id,queries:[{tool:"check_build",expect}]},true),/queries\[0\]/);
    const failed = await tool("preview_changes",{steps:[{...replace,to:"birch_stairs"}],...roofChecks},true);
    assert.match(failed,/queries\[2\].*Expected total = 27, got 0/);
    assert.deepEqual(await batch(roofChecks.queries),verified,"failed expectations preserve the last reviewed draft");
    const broken = [{tool:"inspect_project"},{tool:"read_region",part:"missing"}];
    assert.match(await tool("preview_changes",{steps:[{...replace,to:"birch_stairs"}],queries:broken},true),
                 /queries\[1\]/);
    assert.deepEqual((await batch(queries)).results,combined.results,"failed queries preserve the last draft");
    for (const forbidden of ["batch","apply_proposal","query_selection","preview_changes","render_view","other"])
      await tool("batch",{proposal_id,queries:[{tool:forbidden}]},true);
    for (const queries of [[],Array(17).fill({tool:"check_build"}),[{tool:"check_build",proposal_id}],
                           [{tool:"inspect_project"},{tool:"check_build",bad:true}]])
      await tool("batch",{proposal_id,queries},true);
    assert.match(await tool("batch",{queries:Array(16).fill({tool:"read_region",area:[[0,0,0],[127,0,127]]})},true),/256 KiB/);
    const short = await tool("preview_changes",{proposal_id:p.proposal_id,summary:true});
    assert(!short.plan && !short.samples.length);
    assert.deepEqual(short.report,p.report);
    const full = await tool("preview_changes",{proposal_id:p.proposal_id,sample_limit:64});
    assert.equal(full.samples.length,54);
    assert.equal(full.samples_truncated,false);
    const byPrompt = await tool("preview_changes",{prompt:"Lighten the whole Roof profile",option:1,summary:true});
    assert.equal(byPrompt.plan.steps[0].to,"birch_stairs");
    assert.equal(byPrompt.report.replaced,54);
    await tool("preview_changes",{prompt:"Lighten the whole Roof profile",option:2},true);
  },modern);
}

async function revision() {
  await session([cottage],async ({tool}) => {
    const map = await tool("read_region",roof);
    assert.deepEqual(map.layers,[["A.....B"],[".A...B."],["..A.B.."],["...C..."]]);
    assert.deepEqual(map.palette,["spruce_stairs[facing=east]","spruce_stairs[facing=west]","oak_slab"]);
    assert.deepEqual((await tool("read_region",{...roof,y:6})).layers,[[".A...B."]]);
    await tool("read_region",{...roof,y:9},true);
    const copies = await tool("read_region",{...roof,copies:true,limit:2});
    assert.equal(copies.total,8);
    const rest = await tool("read_region",{...roof,copies:true,offset:copies.next_offset});
    assert.equal(rest.copies[0].index,2);
    assert.equal(rest.copies.at(-1).area[0][2],8);
    const locate = {block:"spruce_stairs",limit:7};
    const positions = new Set();
    do {
      const result = await tool("read_region", locate);
      assert.equal(result.total,54);
      for (const cell of result.cells) positions.add(json(cell.at));
      locate.offset = result.next_offset;
    } while (locate.offset);
    assert.equal(positions.size,54);
    const facing = await tool("read_region",{block:"minecraft:spruce_stairs[half=bottom,facing=east]",limit:128});
    assert.equal(facing.total,27);
    assert(facing.cells.every(c=>c.state==="spruce_stairs[facing=east]"));
    assert.equal((await tool("read_region",{block:"spruce_stairs[half=top]"})).total,0);
    assert.equal((await tool("read_region",{...roof,block:"spruce_stairs[facing=east]"})).total,3);
    for (const block of ["oak_log[axis=q]","oak_log[axis=x,axis=x]","stone[]","oak_log[axis=y","stone]"])
      await tool("read_region",{block},true);
    const first = await tool("preview_changes",{steps:[replace],title:"Test roof",views:[0,1],compare:true});
    assert(first.bytes.length > 2000);
    assert.deepEqual([first.view.width,first.view.height],[1050,800]);
    assert.deepEqual(first.view.area[1],[6,8,8],"original ridge must be in frame");
    const id = {proposal_id:first.proposal_id};
    const inspection = await tool("inspect_project",id);
    assert.equal(inspection.materials["minecraft:oak_stairs"],54);
    assert.equal((await tool("inspect_project",{...id,...roof})).materials["minecraft:oak_stairs"],6);
    assert.equal((await tool("check_build",id)).checked,273);
    const changes = await tool("read_region",{...id,changes:true,limit:2});
    assert.equal(changes.total,54);
    assert.equal(changes.next_offset,2);
    for (const facing of ["east","west"]) {
      const state = "stairs[facing="+facing+"]";
      assert(changes.transitions.some(t => t.before === "spruce_"+state && t.after === "oak_"+state && t.count === 27));
    }
    const remaining = await tool("read_region",{...id,changes:true,offset:2,limit:128});
    assert.equal(remaining.cells.length,52);
    assert.equal(new Set([...changes.cells,...remaining.cells].map(c => json(c.at))).size,54);
    assert.equal((await tool("read_region",{...id,...roof,changes:true})).total,6);
    assert.equal((await tool("read_region",{...id,changes:true,y:8})).total,0);
    await tool("read_region",{changes:true},true);
    const views = await tool("render_view",{...id,compare:true});
    assert.deepEqual(views.views,[0,2]);
    assert.deepEqual(views.area,inspection.bounds);
    const probes = await tool("render_view",{...id,compare:true,pixels:[[300,116],[825,116],[270,500]]});
    const [spruce,oak,ridge] = probes.cells;
    assert.deepEqual([spruce.view,oak.view,ridge.view],[0,0,2]);
    assert.deepEqual([spruce.state,oak.state,ridge.state],
                     ["spruce_stairs[facing=west]","oak_stairs[facing=west]","oak_slab"]);
    assert.deepEqual(oak.at,[4,7,3]);
    assert.deepEqual(spruce.at,oak.at);
    assert.deepEqual(oak.link,{part:"Roof profile",copy_index:2,source_at:[4,7,0]});
    assert.deepEqual(oak.link,spruce.link);
    const section = await tool("render_view",{...id,views:["top","south","west",1],cut_y:4});
    assert.deepEqual(section.area,[[0,0,0],[6,4,8]]);
    assert.deepEqual(section.views,["top","south","west",1]);
    assert(section.bytes.length > 2000);
    const cut = await tool("render_view",{...id,views:section.views,cut_y:4,
                                         pixels:[[262,200],[745,200],[262,600],[788,600]]});
    assert.deepEqual(cut.cells.map(c=>c.view),section.views);
    assert.deepEqual(cut.cells[0].at,[3,4,4]);
    assert.deepEqual(cut.cells[0].normal,[0,1,0]);
    assert(cut.cells.every(c=>c.at[1]<=4));
    await tool("render_view",{views:[0,1,2],pixels:[[525,400]]},true); // unused fourth panel
    for (const pixels of [[[840,40]],[[5,640]],[[2.5,2]],[[-1,0]],[],Array(33).fill([0,0])])
      await tool("render_view",{pixels},true);
    await tool("render_view",{...id,views:["outside"]},true);
    await tool("render_view",{...id,views:[true]},true);
    await tool("render_view",{...id,cut_y:-1},true);
    assert.equal((await tool("query_selection",{...roof,select:false})).selection, null);
    const sample = await tool("query_selection",{...id,...roof,sample_limit:1});
    assert.equal(sample.samples.length,1);
    assert.equal(sample.materials["minecraft:oak_stairs"],6);
    await tool("query_selection",{...id,select:true},true);
    const proposal = await tool("read_region",{...id,...roof});
    assert.deepEqual(proposal.layers,map.layers);
    assert.deepEqual(proposal.palette,map.palette.map(id => id.replace("spruce","oak")));
    assert.deepEqual(await tool("read_region",roof),map,"draft leaves live blocks unchanged");
    await tool("preview_changes",{...id,keep_steps:3},true);
    const bad = await tool("preview_changes",{...id,keep_steps:1,steps:[{...replace,from:"oak_stairs",to:"stone"}]},true);
    assert.match(bad,/Step 2.*shapes/);
    const after = await tool("inspect_project",{summary:true});
    assert(after.reviewed && after.pending_proposal_id === first.proposal_id);
    const next = await tool("preview_changes",{...id,keep_steps:1,steps:[point("stone",[-8,2,1])]});
    assert.equal(next.plan.title,"Test roof");
    assert.equal(next.report.added,1);
    assert.notEqual(next.proposal_id,first.proposal_id);
    await tool("read_region",{...id,...roof},true);
    const back = await tool("preview_changes",{proposal_id:next.proposal_id,keep_steps:1});
    assert.deepEqual(back.report,first.report);
    const swap = await tool("preview_changes",{proposal_id:back.proposal_id,keep_steps:0,steps:[{...replace,to:"birch_stairs"}]});
    assert.equal(swap.report.requiredItems["minecraft:birch_stairs"],54);
    const sheet = await tool("render_view",{proposal_id:swap.proposal_id,views:[0,1,2,3]});
    assert.deepEqual([sheet.width,sheet.height],[1050,800]);
    await tool("render_view",{views:[0],quarter_turns:0},true);
    await tool("render_view",{compare:true},true);
    const trim = {...point("birch_stairs[facing=west]",oak.link.source_at),
                  part:oak.link.part,overwrite:true,linked:true};
    const strip = await tool("preview_changes",{steps:[trim],queries:[
      {tool:"read_region",block:"spruce_stairs",limit:1},
      {tool:"read_region",part:oak.link.part,copies:true,verify:true}
    ]});
    assert.deepEqual([strip.report.replaced,strip.results[0].total,strip.results[1].pending_updates],[9,45,0]);
  });
}
async function editing() {
  await session([], async ({tool}) => {
    const origin = [0,0,0];
    await tool("query_selection",{area:[origin,[1,0,2]]});
    const fill = await tool("preview_changes",{prompt:"Fill the selection with sea lantern"});
    assert.equal(fill.report.added,6);
    const stack = await tool("preview_changes",{prompt:"Fill the selection with glass then stack 4 linked copies along -Z with gap 1"});
    assert.deepEqual(stack.plan.steps[1].offset,[0,0,-4]);
    assert.equal(stack.report.blocks,30);
  });
  await session([], async ({tool}) => {
    const preview = (...steps) => tool("preview_changes",{steps});
    const reject = (...steps) => tool("preview_changes",{steps},true);
    const origin = [0,0,0];
    const solid = box("stone",[-2,-2,-2],[2,2,2]);
    for (const [shape,hollow,count] of [["box",true,98],["ellipsoid",false,81],["cylinder",false,105]]) {
      const result = await preview({...solid,shape,hollow});
      assert.equal(result.report.added,count,shape);
    }
    const line = await preview({...box("glass",[-5,-1,3],[2,6,-4]),shape:"line"});
    const points = [[-5,-1,3],[-4,0,2],[2,6,-4],[-5,0,3]];
    const cells = await tool("read_region",{points,proposal_id:line.proposal_id});
    assert.deepEqual(cells.cells.map(c => c.state),["glass","glass","glass","air"]);
    assert.equal(line.report.added,8);
    const floor = box("bricks",[0,0,0],[4,0,1]);
    const door = point("oak_door[facing=south]",[0,1,0]);
    const bed = point("red_bed[facing=east]",[1,1,1]);
    const placed = await preview(floor, door, bed);
    assert.deepEqual([placed.report.blocks,placed.report.issues],[14,0]);
    const erase = await preview(floor, door, bed, point("air",[0,2,0],[1,1,1]));
    assert.deepEqual([erase.report.blocks,erase.report.issues],[10,0]);
    assert.equal(erase.report.milestones.at(-1).paired_erased,2);
    assert.match(await reject(floor,door,{op:"copy",area:[[0,1,0],[0,1,0]],origin:[3,1,0]}),/both halves/);
    const source = {...box("oak_stairs[facing=west]",origin,[1,0,0]),name:"Keystone"};
    const repeat = {op:"copy",part:"Keystone",origin:[5,0,0],turns:1,mirror:"x",linked:true};
    const propagate = {...replace,part:"Keystone",from:"oak_stairs",to:"spruce_stairs"};
    const linked = await preview(source,repeat,propagate);
    assert.equal(linked.report.milestones.at(-1).linked,2);
    const id = {proposal_id:linked.proposal_id};
    const linkedCopy = (await tool("read_region",{...id,part:"Keystone",copies:true})).copies[0];
    assert.deepEqual(linkedCopy,{area:[[5,0,0],[5,0,1]],index:0,turns:1,mirror:"x"});
    const turned = await tool("read_region",{...id,area:linkedCopy.area});
    assert.deepEqual(turned.palette,["spruce_stairs[facing=south]"]);
    // A hand-edited copy stays untouched during propagation.
    const manual = {...point("glass",[5,0,1]),overwrite:true};
    const exception = await preview(source,repeat,manual,propagate);
    assert.equal(exception.report.milestones.at(-1).skipped,1);
    const audit = proposal_id => tool("read_region",{proposal_id,part:"Keystone",copies:true,verify:true});
    const drift = await audit(exception.proposal_id);
    assert.equal(drift.pending_updates,1);
    assert.deepEqual(drift.update_sample,[[5,0,1]]);
    const patch = {...point("granite_stairs[facing=west]",[1,0,0]),part:"Keystone",
                   overwrite:true,linked:true};
    const precise = await preview(source,repeat,manual,patch);
    assert.equal(precise.report.milestones.at(-1).linked,1);
    const onlyManual = await audit(precise.proposal_id);
    assert.deepEqual(onlyManual.update_sample,[[5,0,1]],"unrelated hand edit is preserved");
    const mismatch = await preview(source,repeat,manual,{...patch,points:[origin,[1,0,0]]});
    const skipped = mismatch.report.milestones.at(-1);
    assert.deepEqual([skipped.skipped,skipped.skipped_copies,skipped.linked],[2,1,0]);
    assert.deepEqual(skipped.conflicts,[{copy_index:0,at:[5,0,1],reason:"different block"}]);
    assert.match(await reject(source,repeat,{...patch,points:[[5,0,1]]}),/inside the source/);
    assert.match(await reject(source,repeat,{...patch,name:"new"}),/omit name/);
    assert.match(await reject(source,{...patch}),/linked copies/);
    const portal = {...door,name:"Portal"};
    const stack = {op:"copy",part:"Portal",offset:[3,0,0],linked:true};
    const brick = {...point("stone",[0,2,0]),part:"Portal",linked:true,overwrite:true};
    const paired = await preview(floor,portal,stack,brick,{op:"check"});
    assert.deepEqual([paired.report.issues,paired.report.milestones[3].linked],[0,2]);
    assert.deepEqual(paired.report.milestones[3].area,[[0,1,0],[0,2,0]]);
    const testDoor = await tool("read_region",{proposal_id:paired.proposal_id,points:[[3,1,0],[3,2,0]]});
    assert.deepEqual(testDoor.cells.map(c=>c.state),["air","stone"]);
    const move = {op:"transform",part:"Keystone",offset:[1,0,0]};
    const overlap = await preview(source,repeat,move);
    assert.deepEqual((await audit(overlap.proposal_id)).source,[[1,0,0],[2,0,0]]);
    assert.equal((await audit(overlap.proposal_id)).pending_updates,0);
    const rotate = {op:"transform",part:"Keystone",origin:[-10,0,-12],turns:1};
    const relocated = await preview(source,repeat,rotate,propagate);
    const turnedLinks = await audit(relocated.proposal_id);
    assert.deepEqual(turnedLinks.source,[[-10,0,-12],[-10,0,-11]]);
    assert.equal(turnedLinks.pending_updates,0);
    assert.equal(relocated.report.milestones.at(-1).linked,2);
    const assembly = await preview(source,repeat,{op:"transform",area:[origin,[5,0,1]],mirror:"z",turns:2,offset:[0,1,-1]});
    assert.equal((await audit(assembly.proposal_id)).pending_updates,0);
    await reject(source,repeat,{...move,offset:[5,0,0]});
    await reject(source,repeat,{op:"transform",area:[origin,origin],offset:[-1,0,0]});
    await reject(source,{...move,origin:origin});
    await reject(source,{...rotate,origin:[0,0,30000000]});
    await reject(source,point("stone",[2,0,0]),move);
    // Two named selections can share one footprint. Only one has copies.
    const second = {...source,name:"Visible",block:"birch_stairs",overwrite:true};
    const shared = await preview(source,second,{...repeat,part:"Visible"},{...propagate,from:"birch_stairs",part:"Visible"});
    assert.equal(shared.report.milestones.at(-1).linked,2);
    await reject(source,second,{...repeat,part:"Visible"},{...propagate,from:"birch_stairs"});
    const sharedRing = await preview(source,second,{op:"radial",part:"Visible",pivot:[0,0,-5],linked:true});
    assert.equal(sharedRing.report.milestones.at(-1).part,"Visible");
    const pin = {...point("stone",[-2,0,0]),name:"Pin"};
    const radial = {op:"radial",part:"Pin",pivot:[0,0,0],linked:true};
    const ring = await preview(pin,radial);
    assert.equal(ring.report.blocks,4);
    const rotated = await tool("read_region",{proposal_id:ring.proposal_id,part:"Pin",copies:true});
    assert.deepEqual(rotated.copies.map(c => c.turns).sort(),[1,2,3]);
    assert.equal((await preview(pin,{...radial,pivot:[0.5,0,0.5],count:2})).report.blocks,2);
    await reject(pin,{...radial,count:3});
    await reject(pin,{...radial,pivot:[0.1,0,0]});
    await reject(pin,{...radial,axis:"x"});
    const mix = {op:"mix",from:"stone",palette:["diorite","andesite","stone"],weights:[1,3,7],seed:439};
    const weather = await preview(solid,mix);
    assert.deepEqual((await preview(solid,mix)).report,weather.report);
    assert.equal(weather.report.milestones[1].counts.reduce((a,b) => a+b,0),125);
    await reject(solid,{...mix,weights:[1,2]});
    await reject(solid,{...mix,palette:["birch_stairs"],weights:[1]});
    const pattern = {op:"pattern",origin:[-4,-2,-1],layers:[["ABB","B.A"],["AAA","..B"]],palette:["quartz_block","glass"]};
    const stamp = await preview(pattern);
    const exact = await tool("read_region",{proposal_id:stamp.proposal_id});
    assert.deepEqual([exact.palette,exact.layers],[pattern.palette,pattern.layers]);
    const cut = await preview(pattern,{op:"pattern",origin:pattern.origin,layers:[[".A."]],palette:["air"]});
    assert.equal(cut.report.blocks,8);
    assert.match(await reject(pattern,{...pattern,palette:["glass","quartz_block"]}),/Occupied cell/);
    const seed = await preview(pin);
    for (const bad of [
      [{...pattern,layers:[["ABC"]]}],[{...pattern,layers:[["A","BB"]]}],[{...pattern,layers:[["A","B"],["A"]]}],
      [{...pattern,origin:[30000000,0,0]}],[{...pin,points:[[1,2,0.4]]}],[{...pin,points:[origin],shape:"box"}],
      [{...pin,block:"oak_log[axis=w]"}],[{...pin,block:"oak_log[axis=z,axis=x]"}],[{...pin,block:"oak_log[]"}],
      [{...pin,block:"chest"}],[{...pin,block:"command_block"}],[{...pin,block:"stone{tag:1}"}],
      [{...pin,block:"mod:glass"}],[{...pin,block:"air[foo=true]"}],[{...pin,overwrite:"true"}],
      [{...pin,nbt:{}}],[{...pin,points:[[30000001,0,0]]}],[box("stone",origin,[30000000,30000000,30000000])],
      [source,{...repeat,origin:[1,0,0]}],[source,{...repeat,offset:[0,0,2]}],
      [pin,{op:"copy",part:"Pin",count:1024,offset:[30000000,0,0]}],
      [pin,{op:"copy",part:"Pin",origin:origin,count:3}],[pin,{op:"copy",part:"Pin",offset:origin}],
      Array(13).fill(pin)
    ]) await reject(...bad);
    assert.equal((await tool("inspect_project")).pending_proposal_id,seed.proposal_id);
    assert.equal((await tool("inspect_project")).blocks,0);
  });
}

async function sites() {
  await session([example("Suncrest Viaduct.strata")],async ({tool}) => {
    const draft = await tool("preview_changes",{prompt:"Widen the road by two along Z, repeat the centre"});
    const edit = {proposal_id:draft.proposal_id,changes:true};
    const tail = await tool("read_region",{...edit,offset:2899});
    assert.equal(tail.total,2904);
    assert.equal(tail.cells.length,5,"all changed cells available beyond the 2048-cell highlight cap");
    const gate = await tool("read_region",{...edit,part:"Sun gate"});
    assert.equal(gate.total,0,"unchanged gate");
    assert.equal((await tool("read_region",{...edit,part:"Copper spire"})).total,0);
  });
  await session([example("Furnished Shop.strata")],async ({tool}) => {
    const map = await tool("read_region");
    assert.equal(map.occupied,472);
    assert.equal((await tool("read_region",{design_only:true})).occupied,68);
    assert(map.survey_keys.length && map.protected.length && map.block_data_sample.length);
    const points = [[0,60,0],[0,61,0],[4,62,5]];
    const query = await tool("read_region",{points});
    assert(query.cells[0].protected && query.cells[0].source === "survey");
    assert(query.cells[2].block_data && query.cells[2].source === "design");
    const search = await tool("read_region",{block:"minecraft:chest"});
    assert(search.cells.every(c => c.block_data) && search.total === 2);
    const deny = step => tool("preview_changes",{steps:[step]},true);
    assert.match(await deny({...point("glass",points[0]),overwrite:true}),/Protected/);
    assert.match(await deny(point("air",points[1])),/survey/);
    assert.match(await deny({...point("glass",points[2]),overwrite:true}),/block data/);
    assert.match(await deny({op:"copy",area:[points[2],points[2]],origin:[-5,0,0]}),/block data/);
    assert.deepEqual(await tool("read_region",{points}),query);
  });
  await session([example("Briarwind Mill.strata")],async ({tool}) => {
    const sail = await tool("read_region",{part:"Sails and hub"});
    assert.equal(sail.origin[0],-18);
    assert(sail.occupied > 20);
    const points = [[-22,0,-17],[29999999,0,0]];
    const sparse = await tool("preview_changes",{steps:[point("glass",points[1])]});
    const read = {proposal_id:sparse.proposal_id,area:points,block:"glass"};
    assert((await tool("read_region",read)).total >= 1);
    for (const bad of [{points,area:points},{points,limit:1},{part:"Sails and hub",copies:true,y:3},
                        {block:"air"},{block:"oak_log[axis=down]"},{limit:4},{area:points}])
      await tool("read_region",bad,true);
  });
  await session([path.join(__dirname,"../trials/waterfront.strata")],async ({tool}) => {
    const summary = await tool("inspect_project",{summary:true});
    assert.equal(summary.route_names.length,40);
    assert(size(summary) < 800);
    await tool("read_region",{},true);
    const open = await tool("trace_route",{name:"A1"});
    const summaryRoute = await tool("trace_route",{name:"A1",summary:true});
    assert(summaryRoute.reachable && !summaryRoute.path);
    const shut = await tool("trace_route",{name:"A1",doors:false});
    assert(open.reachable && !shut.reachable);
    assert.deepEqual(shut.obstacle,[5,1,5]);
    assert.match(shut.obstacle_block,/spruce_door/);
    const door = await tool("read_region",{points:[shut.obstacle]});
    assert.match(door.cells[0].state,/spruce_door/);
    await tool("trace_route",{name:"A1",area:open.area},true);
    await tool("trace_route",{name:"A100"},true);
  });
}

function exportsFromDraft() {
  const plan = JSON.parse(fs.readFileSync(example("Four Lanterns Court.plan.json")));
  const draft = ["--draft",plan];
  const shop = [example("Furnished Shop.strata"),"--draft","@"+example("East Counter.plan.json")];
  const checks = ["--checks",require("../trials/east-counter.checks.json")];
  const projectToken = agent([plan]).review_token;
  assert.match(agent(["help","export"]).usage,/export bp\|litematic/);
  agent(["export","bp"],{error:/Nothing to export/});
  agent([...draft,"export","strata"],{error:/export bp/});
  agent(["--editor","export","bp"],{error:/export bp/});
  let prev;
  for (const format of ["bp","litematic"]) {
    const args = [...draft,"export",format];
    const png = output(format+"-preview.png");
    const preview = agent([...args,"--png",png]);
    const {review_token,export:delivery} = preview;
    assert(delivery.roundtrip_verified && !preview.saved && delivery.format===format && delivery.thumbnail);
    assert.equal(path.normalize(preview.png),png);
    const image = fs.readFileSync(png);
    assert.deepEqual([image.readUInt32BE(16),image.readUInt32BE(20)],[512,512]);
    agent([...args,"--png",png],{error:/new .png/});
    assert.deepEqual([delivery.blocks,delivery.clear_cells,delivery.objects,delivery.standalone.issues],
                     [873,0,0,0]);
    assert.equal(delivery.title,"Four Lanterns Court");
    assert(delivery.warnings.some(w=>w.includes("Part links")));
    assert.notEqual(review_token,projectToken);
    assert.notEqual(review_token,prev);
    const file = output("reviewed."+format);
    const save = ["--approve",review_token,"--output",file];
    agent([...args,"--output",file],{error:/--approve/});
    agent([...args,"--approve",review_token],{error:/--output/});
    agent([...args,"--approve",review_token,"--output",file+".strata"],{error:/new \./});
    agent([...args,"--approve",prev||projectToken,"--output",file],{error:/mismatch/});
    agent([...shop,"export",format,...save],{error:/mismatch/});
    const failed = {queries:[{tool:"read_region",changes:true,expect:{total:872}}]};
    agent([...args,"--checks",failed,...save],{error:/got 873/});
    const unused = output(format+"-failed.png");
    agent([...args,"--checks",failed,"--png",unused],{error:/got 873/});
    agent([...args,...save,"--png",unused],{error:/Omit --png/});
    assert(!fs.existsSync(unused));
    assert(!fs.existsSync(file));
    const published = agent([...args,...save]);
    assert(published.saved && published.file==="reviewed."+format);
    assert.deepEqual(published.export,delivery);
    assert(!("review_token" in published));
    const bytes = fs.readFileSync(file);
    agent([...args,...save],{error:/new \./});
    assert.deepEqual(fs.readFileSync(file),bytes);
    const diff = agent([...draft,"diff",file]);
    assert(diff.partsChanged && !diff.objectsChanged);
    assert.deepEqual([diff.added,diff.removed,diff.replaced,diff.changedIntent],[0,0,0,0]);
    assert.equal(agent([file,"inspect_project",{summary:true}]).title,"Four Lanterns Court");
    const edited = [...shop,"export",format,...checks];
    const revised = agent(edited);
    assert(revised.export.roundtrip_verified && revised.export.objects===8 &&
           revised.export.warnings.some(s=>s.includes("terrain")));
    assert.equal(revised.export.title,"Furnished Shop");
    assert(revised.results.every(r=>r.verified));
    const counter = output("counter."+format);
    assert(agent([...edited,"--approve",revised.review_token,"--output",counter]).saved);
    assert(agent([...shop,"diff",counter]).same_design);
    const converted = agent([counter,"export",format]);
    assert(converted.export.roundtrip_verified && !converted.plan && !converted.report);
    prev = review_token;
  }
}

async function shop() {
  const file = example("Furnished Shop.strata"), source = fs.readFileSync(file);
  const plan = JSON.parse(fs.readFileSync(example("East Counter.plan.json")));
  const [sign,stock] = plan.steps;
  const checks = require("../trials/east-counter.checks.json");
  const all = {details:true};
  const baseline = agent([file,"read_region",all]);
  assert.equal(baseline.total,20);
  assert.equal(baseline.details.filter(r=>r.kind==="Object").length,8);
  assert.equal(baseline.details.filter(r=>r.kind==="Equipment").length,2);
  assert.equal(baseline.details.filter(r=>r.kind==="Banner").length,2);
  const expected = structuredClone(baseline);
  for (const row of expected.details.filter(r=>r.at[0]===13)) {
    if (row.side==="front") row.lines[0] = sign.text;
    if (row.kind==="Stock") row.quantity = stock.quantity;
  }
  await session(["--compact",file],async ({tool})=>{
    assert.equal((await tool("inspect_project",{summary:true})).objects,8);
    const first = await tool("read_region",{...all,limit:8});
    const last = await tool("read_region",{...all,offset:first.next_offset});
    assert.deepEqual([...first.details,...last.details],baseline.details);
    for (const mixed of [{block:"oak_sign"},{copies:true},{points:[sign.at]},{design_only:true}])
      await tool("read_region",{...all,...mixed},true);
    const {report,proposal_id,results} = await tool("preview_changes",{...plan,...checks});
    assert.deepEqual(results,checks.queries.map(()=>({verified:true})));
    assert.equal(report.data_only,2);
    assert.deepEqual(report.stock_delta,{"minecraft:diamond":12});
    assert(!report.objectsChanged && !report.partsChanged);
    assert.deepEqual(report.milestones.map(m=>[m.before,m.after]),[["West gate","East gate"],[12,24]]);
    assert.deepEqual(report.requiredItems,{});
    const diff = await tool("read_region",{proposal_id,changes:true});
    assert(diff.cells.every(c=>c.data_only && c.before===c.after));
    const invalid = [
      {...sign,text:"bad\nline"},{...sign,line:0},{...sign,side:"top"},{...sign,text:"West gate"},
      {...sign,slot:1},{...sign,at:stock.at},{...sign,at:[0,60,0]},{...sign,at:[13,62,4]},
      {...stock,item:"emerald"},{...stock,slot:7},{...stock,quantity:0},{...stock,quantity:65},
      {...stock,at:sign.at},{...stock,item:undefined},{...stock,nbt:"{}"}
    ];
    for (const change of invalid) await tool("preview_changes",{steps:[change]},true);
    assert.deepEqual(await tool("read_region",{...all,proposal_id}),expected);
    assert.deepEqual(await tool("read_region",all),baseline);
  });
  const args = [file,plan,"--checks",checks];
  const {review_token} = agent(args);
  const destination = output("East.strata");
  const save = ["--output",destination,"--approve",review_token];
  agent([file,{steps:[sign,{...stock,quantity:25}]},...save],{error:/mismatch/});
  assert(!fs.existsSync(destination));
  assert(agent([...args,...save]).saved);
  assert.deepEqual(agent([destination,"read_region",all]),expected);
  const diff = agent([file,"diff",destination]);
  assert.equal(diff.data_only,2);
  assert(!diff.objectsChanged && !diff.partsChanged);
  assert(agent([file,"--draft",plan,"diff",destination]).same_design);
  assert.deepEqual(fs.readFileSync(file),source);
}

async function main() {
  await cli();
  await imports();
  mill();
  await shop();
  exportsFromDraft();
  court();
  await discovery();
  await revision();
  await editing();
  await sites();
}
main().finally(() => fs.rmSync(dir,{recursive:true,force:true})).catch(error => {
  console.error(error);
  process.exitCode = 1;
});
