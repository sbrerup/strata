"use strict";

// Offline protocol replay. This never approves, saves or contacts a planner.
// Usage: node trials/agent-bench.js path/to/strata [path/to/original-strata]
const assert = require("node:assert/strict");
const {createHash} = require("node:crypto");
const {readFileSync} = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const {spawnSync} = require("node:child_process");
const {performance} = require("node:perf_hooks");
const {env, session} = require("../tests/mcpclient");
const {tasks} = require("./assist");

const file = task => path.resolve(__dirname, tasks[task].file);
const edits = {
  cottage: {op:"replace", part:"Roof profile", from:"spruce_stairs", to:"oak_stairs", linked:true},
  viaduct: {op:"resize", part:"Road and parapets", axis:"z", length:13, mode:"repeat",
            fixedStart:5, fixedEnd:5, bay:1, centerLinked:true},
  waterfront: {op:"district", raise:3, street:9, floors:3, roof:"brick"}
};
const access = {area:[[2,0,2],[8,6,11]], start:[5,1,2], finish:[4,5,8]};
function timings(samples) {
  samples.sort((a,b) => a-b);
  const runs = samples.length;
  const middle = (samples[Math.floor((runs-1)/2)]+samples[Math.floor(runs/2)])/2;
  return {runs, median_ms:+middle.toFixed(3), p95_ms:+samples[Math.ceil(runs*.95)-1].toFixed(3)};
}

// Measure an actual first request, including the initialize notification,
// catalog, protocol framing and (for compact clients) an operation lookup.
// Drop the intentionally invalid request and ping from the regression helper.
async function fresh(binary, old, key) {
  const task = tasks[key], step = edits[key];
  const modes = old ? ["baseline","full","compact"] : ["full","compact"];
  const row = {};
  async function attempt(mode) {
    const program = mode === "baseline" ? old : binary;
    const args = mode === "compact" ? ["--compact",file(key)] : [file(key)];
    const bytes = {request:0,reply:0};
    const wire = (side,amount) => { bytes[side]+=amount; };
    const start = performance.now();
    await session(args, async ({rpc,tool})=>{
      const {tools} = await rpc("tools/list");
      assert(tools.some(t=>t.name==="preview_changes"));
      if (mode==="compact") {
        const definition = await tool("describe_step",{op:step.op});
        assert(definition.required.includes("op"));
      }
      const info = await tool("inspect_project",mode === "compact" ? {summary:true} : {});
      if (step.part) assert(info.parts.some(p=>p.name===step.part));
      const plan = {steps:[step]};
      if (mode==="compact")
        Object.assign(plan,{summary:true,queries:[{tool:"inspect_project",summary:true}]});
      const result = await tool("preview_changes",plan);
      const draft = mode === "compact" ? result.results[0] :
        await tool("inspect_project",{proposal_id:result.proposal_id});
      const elapsed = performance.now()-start;
      const {added,removed,replaced,issues} = result.report;
      assert.deepEqual([draft.blocks,added+replaced,removed,issues],[task.blocks,task.changed,task.removed,0]);
      bytes.elapsed = elapsed;
    },undefined,{binary:program,wire,preflight:false});
    return bytes;
  }
  // Alternate who runs first. Across twelve measured rounds each mode
  // occupies each position equally, even with no baseline executable.
  for (let round=0; round<=12; ++round) {
    for (let i=0; i<modes.length; ++i) {
      const mode = modes[(round+i)%modes.length];
      const {request,reply,elapsed} = await attempt(mode);
      if (!round) row[mode] = {request,reply,total:request+reply,elapsed_ms:[]};
      else {
        const sample = row[mode];
        assert.deepEqual([request,reply],[sample.request,sample.reply],"transfer size for "+mode+" "+key);
        sample.elapsed_ms.push(+elapsed.toFixed(3));
      }
    }
  }
  for (const result of Object.values(row))
    Object.assign(result,timings([...result.elapsed_ms]));
  return row;
}

async function measure(binary, mode) {
  const compact = mode === "compact";
  const stats = {};
  let last;
  const observe = record => { last = record; };
  const save = key => {
    const {request,reply,text} = last;
    stats[key] = {request,reply,text};
  };
  const repeat = async (task, count, fn) => {
    await fn(); // Warm up even when this is the first call in the session.
    const samples = [];
    for (let i=0; i<count; i++) {
      await fn();
      samples.push(last.elapsed);
    }
    save(task);
    Object.assign(stats[task], timings(samples));
  };
  for (const [key, step] of Object.entries(edits)) {
    await session([...(compact ? ["--compact"] : []),file(key)], async ({rpc,tool}) => {
      const {tools} = await rpc("tools/list");
      stats.catalog = {reply:last.reply, tools:tools.length};
      const index = await tool("inspect_project",compact ? {summary:true} : {});
      save(key + "_index");
      if (step.part) assert(index.parts.some(p => p.name === step.part));
      if (key === "cottage" && !compact) {
        const selection = await tool("query_selection");
        assert.equal(selection.occupied, 273);
        save("cottage_selection");
      }
      if (key === "waterfront") {
        await repeat("route",31,async () => {
          const route = await tool("trace_route",compact ? {name:"A1"} : access);
          assert.equal(route.reachable, true);
          assert.equal(route.vertical, 4);
          assert.deepEqual(route.path.at(-1), access.finish);
        });
      }
      let preview;
      await repeat(key + "_preview",key === "cottage" ? 21 : key === "viaduct" ? 9 : 5,async () => {
        preview = await tool("preview_changes",{steps:[step]});
        const {added,replaced,removed,issues} = preview.report;
        const task = tasks[key];
        assert.deepEqual([added+replaced,removed,index.blocks+added-removed,issues],
                         [task.changed,task.removed,task.blocks,0]);
      });
      const draft = await tool("inspect_project",{proposal_id:preview.proposal_id,...(compact ? {summary:true}: {})});
      save(key + "_draft");
      assert.equal(draft.blocks,tasks[key].blocks);
      const flow = [stats[key+"_index"],stats[key+"_preview"],stats[key+"_draft"]];
      const sum = name => flow.reduce((sum,row) => sum + row[name],0);
      stats[key + "_flow"] = {calls:flow.length, request:sum("request"), reply:sum("reply"), text:sum("text")};
      if (compact) {
        const checked = await tool("preview_changes",{
          steps:[step],summary:true,queries:[{tool:"inspect_project",summary:true}]
        });
        assert.deepEqual(checked.report,preview.report);
        assert.deepEqual(checked.results,[{...draft,pending_proposal_id:checked.proposal_id}]);
        const packed = {calls:2};
        for (const field of ["request","reply","text"])
          packed[field] = flow[0][field] + last[field];
        stats[key + "_combined"] = packed;
        if (key === "cottage") {
          // Keep the seven checks identical. Separate the benefit of paging
          // to a single sample from that of verifying the fields in Strata.
          const {queries} = require("./oak-roof.checks.json");
          const ordinary = queries.map(({expect,...request}) => request);
          const paged = ordinary.map(q => q.tool === "read_region" ? {...q,limit:1} : q);
          for (const [mode,requests] of Object.entries({ordinary,paged,verified:queries})) {
            await repeat("roof_checks_" + mode,15,async () => {
              const {results} = await tool("batch",{proposal_id:checked.proposal_id,queries:requests});
              assert.equal(results.length,queries.length);
              for (const [i,value] of results.entries()) {
                if (mode === "verified") assert.deepEqual(value,{verified:true});
                else for (const [k,v] of Object.entries(queries[i].expect)) assert.deepEqual(value[k],v);
              }
            });
          }
        }
      }
    }, undefined, {binary,observe});
  }
  return stats;
}
function cli(binary, args) {
  const ms = [];
  let bytes;
  for (let n=0; n<=15; n++) {
    const start = performance.now();
    const result = spawnSync(binary,["--agent",...args],{env,timeout:10000});
    if (n) ms.push(performance.now()-start);
    assert.equal(result.status,0,result.stderr.toString());
    JSON.parse(result.stdout);
    bytes = result.stdout.length;
  }
  return {stdout:bytes,...timings(ms)};
}

// Time repeat picks after an actual contact sheet. Different local resource
// packs can change the image or the hit, so compare within each session.
async function visual(binary, project) {
  let last;
  const views = [0,2], pixels = [[318,220],[880,183]];
  const output = {views,pixels};
  await session(["--compact",project],async ({tool})=>{
    const index = await tool("inspect_project",{summary:true});
    output.blocks = index.blocks;
    const image = await tool("render_view",{views});
    assert.deepEqual([image.width,image.height],[1050,400]);
    output.png_bytes = image.bytes.length;
    output.warnings = image.warnings || [];
    const args = {views,pixels};
    const sample = await tool("render_view",args);
    output.hits = sample.cells.filter(cell=>cell.at).length;
    assert.equal(sample.cells.length,pixels.length);
    const times = [];
    for (let i=0; i<15; ++i) {
      const again = await tool("render_view",args);
      times.push(last.elapsed);
      assert.deepEqual(again,sample);
    }
    output.pick = {request:last.request,reply:last.reply,text:last.text,...timings(times)};
  }, undefined, {binary,observe:record=>{last=record;}});
  return output;
}

// Replay the topics, candidate materials and checks from the courtyard trial.
// Compare identical queries on this binary. Several help topics intentionally
// return short signatures instead of the full single-operation JSON schemas.
function courtyard(binary) {
  const topics = ["draw","pattern","radial","copy","trace_route","render_view","route","preview_changes"];
  const ids = ["cut_copper_stairs","oxidized_cut_copper_stairs","oxidized_cut_copper_slab",
    "oxidized_cut_copper","dark_oak_log","polished_blackstone_bricks","lantern","chain",
    "azalea_leaves","stone_brick_wall","waxed_copper_block","iron_chain",
    "polished_blackstone_brick_stairs","flowering_azalea_leaves","stripped_mangrove_log"];
  const draft = ["--draft","@" + path.resolve(__dirname,"../examples/Four Lanterns Court.plan.json")];
  const {queries} = require("./four-lanterns.checks.json");
  function run(list) {
    let bytes = 0;
    const start = performance.now();
    const values = list.map(args => {
      const result = spawnSync(binary,["--agent",...args],{env,timeout:10000});
      assert.equal(result.status,0,result.stderr.toString());
      bytes += result.stdout.length;
      return JSON.parse(result.stdout);
    });
    return {elapsed:performance.now()-start,bytes,values};
  }
  const separate = [
    ...topics.map(name => ["help",name]),
    ...ids.map(query => ["lookup_blocks",JSON.stringify({query})]),
    ...queries.map(({tool,...fields}) => [...draft,tool,JSON.stringify(fields)])
  ];
  const together = [["help",...topics],["blocks",...ids],[...draft,"batch",JSON.stringify({queries})]];
  const single = [], grouped = [];
  let first, second;
  for (let i=0; i<=7; ++i) {
    first = run(separate);
    second = run(together);
    const [guide,blocks,checks] = second.values;
    for (const [i,name] of topics.entries()) {
      assert.equal(guide[name].use,first.values[i].description);
      assert(Object.keys(guide[name].fields).length);
    }
    assert.deepEqual(blocks.results,first.values.slice(topics.length,topics.length+ids.length));
    assert.deepEqual(checks.results,first.values.slice(topics.length+ids.length));
    const [index,check,links,diff,...routesAndMap] = checks.results;
    assert.equal(index.blocks,873);
    assert.equal(check.issues,0);
    assert.equal(links.pending_updates,0);
    assert.equal(diff.total,873);
    for (const route of routesAndMap.slice(0,4))
      assert(route.reachable && route.path.length === 17);
    if (i) {
      single.push(first.elapsed);
      grouped.push(second.elapsed);
    }
  }
  return {
    individual:{processes:separate.length,stdout:first.bytes,...timings(single)},
    grouped:{processes:together.length,stdout:second.bytes,...timings(grouped)}
  };
}

async function run([binary,old]) {
  if (!binary) throw new Error("Supply a Strata executable, optionally followed by the baseline executable.");
  const hash = file => createHash("sha256").update(readFileSync(file)).digest("hex");
  const output = {
    environment:{platform:process.platform,arch:process.arch,cpu:os.cpus()[0]?.model.trim(),
                 node:process.version,binary:hash(binary),baseline:old && hash(old)}
  };
  if (old) output.baseline = await measure(old, "baseline");
  output.full = await measure(binary, "full");
  output.compact = await measure(binary, "compact");
  output.fresh = {};
  for (const key of Object.keys(edits))
    output.fresh[key] = await fresh(binary,old,key);
  output.cli = {
    help:cli(binary,[]),
    map:cli(binary,[file("cottage"),"read_region",'{"part":"Roof profile"}']),
    route:cli(binary,[file("waterfront"),"route",'{"name":"A1"}']),
    courtyard:courtyard(binary)
  };
  output.visual = {
    cottage:await visual(binary,file("cottage")),
    mill:await visual(binary,path.resolve(__dirname,"../examples/Briarwind Mill.litematic")),
    waterfront:await visual(binary,file("waterfront"))
  };
  console.log(JSON.stringify(output,null,2));
}
run(process.argv.slice(2)).catch(error => { console.error(error); process.exitCode = 1; });
