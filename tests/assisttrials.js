"use strict";

// Synthetic fixtures for the separate Manual / Assist trial. No recorded timings.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");
const {tasks, method, delivery, valid, score, merge, waterfrontTarget} = require("../trials/assist.js");
const file = name => path.join(__dirname, "../trials", name);
const record = (brief, round, order) => ({
  id: [brief, round, order].join("-"), date: "synthetic", brief, builder: "test", round, order,
  setup: "test rig", planner: "local", mode: method(round, order), notes: "synthetic",
  revision: method(round, order) === "Assist" ? 3500 : 5000,
  transfer: 1500, verification: 3000, repair: 0, wait: 180000, status: "complete",
  changed: tasks[brief].changed, removed: tasks[brief].removed, blocks: tasks[brief].blocks,
  errors: 0, external: 0, unintended: 0, native: true, placed: true, verified: true, condition: true
});
for (const [key, task] of Object.entries(tasks)) {
  assert(fs.statSync(file(task.file)).size > 0);
  const runs = [record(key,1,1), record(key,1,2), record(key,2,1), record(key,2,2)];
  const first = runs[0];
  const change = patch => score([{...first, ...patch}, ...runs.slice(1)], key);
  assert.deepEqual(runs.map(r => r.mode), ["Manual","Assist","Assist","Manual"]);
  assert.match(score([],key), /No runs/);
  assert.match(score([first],key), /matched/);
  assert.match(score(runs.slice(0,2),key), /balance/);
  assert.match(score(runs,key), /Assist faster.*5.00 \/ 3.50.*9.50 \/ 8.00/);
  assert.match(score([...runs, first],key), /Duplicate/);
  assert.equal(delivery(first), 9500);
  for (const patch of [{setup:"other"}, {verified:false}, {planner:"other"}, {placed:false},
                       {condition:false}, {errors:null}, {native:false}, {status:"blocked"}])
    assert.match(change(patch), /^Open/);
  for (const patch of [{unintended:1}, {errors:1}, {changed:0}, {blocks:0}, {removed:333}, {external:1}])
    assert.match(change(patch), /Review accuracy/);
  assert.match(change({revision:2000}), /Speed target unmet/); // tied revision medians
  assert.match(score(runs.map(r => r.mode === "Assist" ? {...r, repair:2000} : r), key), /Speed target unmet/);
  for (const patch of [{round:-1}, {mode:"Assist"}, {repair:-1}, {errors:0.5}, {changed:"0"}, {date:""}])
    assert(!valid({...first,...patch}));
}
const water = {...record("waterfront", 1, 2), revision:1198000, repair:499};
assert(waterfrontTarget(water));
assert(!waterfrontTarget({...water, repair:500}));
assert(!waterfrontTarget({...water, errors:1}));
assert(!waterfrontTarget({...water, status:"blocked"}));
assert(!waterfrontTarget({...water, placed:false}));
assert(!waterfrontTarget(record("cottage",1,2)));
assert.throws(() => merge([], [[water]]));

function exerciseTimer() {
  const html = fs.readFileSync(file("assist.html"), "utf8");
  const controls = {};
  let ms = 0, tick, download, closing;
  const element = () => ({
    children: [], value: "", checked: false, hidden: false, disabled: false,
    append(item) { this.children.push(item); },
    add(item) { this.value ||= item.value; this.append(item); },
    insertRow() { const row = element(); this.append(row); return row; },
    insertCell() { return this.insertRow(); },
    replaceChildren(...items) { this.children = items; },
    click() {
      assert(!this.hidden && !this.disabled);
      if (this.download) download = this.href;
      else this.onclick();
    },
    checkValidity() { return true; }, remove() {}
  });
  for (const [,id] of html.matchAll(/\bid="([^"]+)"/g)) controls[id] = element();
  const context = vm.createContext({
    document: {body:element(), createElement:element, getElementById:id=>controls[id]},
    Option: class { constructor(text,value) { this.value=value; } },
    performance: {now:()=>ms}, setInterval:fn=>{tick=fn;}, setTimeout:()=>{},
    window: {addEventListener:(event,fn)=>{closing=fn;}},
    URL: {createObjectURL:blob=>blob.parts[0]}, Blob: class {constructor(parts) {this.parts=parts;}}
  });
  const script = html.match(/<script src="([^"]+)"/)[1];
  vm.runInContext(fs.readFileSync(file(script), "utf8"), context);
  const c = controls;
  c.start.click();
  assert(c.request.hidden && c.resultFields.disabled);
  c.builder.value = "Builder";
  c.round.value = "1";
  c.planner.value = "local";
  c.setup.value = "lab";
  c.start.click();
  assert(c.setupFields.disabled && !c.request.hidden);
  ms += 3200; c.pause.click();
  ms += 9000; tick();
  assert(c.advance.disabled && c.clock.textContent === "00:00:09");
  c.pause.click(); c.advance.click();
  ms += 1150; c.advance.click();
  ms += 4500; c.repair.click();
  ms += 320; c.advance.click();
  assert(!c.resultFields.disabled);
  for (const [key,value] of Object.entries(record("cottage",1,1))) {
    if (typeof value === "boolean") c[key].checked = value;
    else if (["changed","removed","blocks","errors","unintended","external","notes"].includes(key))
      c[key].value = String(value);
  }
  c.save.click();
  assert.match(c.order.textContent, /2 of 2 · Assist/);
  let warn = false;
  closing({preventDefault:()=>{warn=true;}});
  assert(warn);
  c.start.click();
  ms += 300; c.block.click();
  c.notes.value = "example blocker"; c.save.click();
  assert(c.start.disabled);
  c.download.click();
  const payload = JSON.parse(download);
  const [first,blocked] = payload.runs;
  assert.equal(first.wait, 9000);
  assert.equal(first.repair, 320);
  assert.equal(delivery(first), 9170);
  assert.equal(blocked.status,"blocked");
  assert.equal(blocked.changed,null);
  assert.equal(merge([], [payload,payload]).length,2);
  assert.throws(() => merge([first], [{...payload, runs:[{...first, revision:50}]}]));
  warn = false;
  closing({preventDefault:()=>{warn=true;}});
  assert(!warn);
}
exerciseTimer();
console.log("Assist trial scoring, timer and JSON checks passed with synthetic fixtures.");

// With the path of a program, this also checks the published tasks against its
// engine. These read-only previews never enter the timing dataset.
// Usage: node tests/assisttrials.js [path/to/strata]
async function checkEngine(binary) {
  const {spawn} = require("node:child_process");
  const {once} = require("node:events");
  const {createInterface} = require("node:readline");
  const steps = {
    cottage: {op:"replace", from:"spruce_stairs", to:"oak_stairs", linked:true},
    viaduct: {op:"resize", axis:"z", length:13, mode:"repeat", fixedStart:5, fixedEnd:5, bay:1, centerLinked:true},
    waterfront: {op:"district", raise:3, street:9, floors:3, roof:"brick"}
  };
  for (const [key, task] of Object.entries(tasks)) {
    const part = task.select.match(/^Select (.*) in Parts\.$/)?.[1];
    const step = part ? {...steps[key], part} : steps[key];
    const _meta = {"io.modelcontextprotocol/protocolVersion":"2026-07-28",
                   "io.modelcontextprotocol/clientCapabilities":{}};
    const child = spawn(binary, ["--mcp", file(task.file)], {timeout:15000, stdio:["pipe","pipe","inherit"]});
    const done = once(child, "close");
    const lines = createInterface({input:child.stdout})[Symbol.asyncIterator]();
    let id = 0;
    async function tool(name, args = {}) {
      child.stdin.write(JSON.stringify({jsonrpc:"2.0", id:++id, method:"tools/call",
        params:{_meta, name, arguments:args}}) + "\n");
      const {result} = JSON.parse((await lines.next()).value);
      assert(!result.isError, result.content[0].text);
      return result.structuredContent;
    }
    let before, preview, after;
    try {
      before = await tool("inspect_project");
      preview = await tool("modify_component", step);
      after = await tool("inspect_project", {proposal_id:preview.proposal_id});
    } finally {
      child.stdin.end();
      assert.equal((await done)[0], 0);
    }
    assert.equal(before.title, key === "waterfront" ? "Original waterfront" : task.title);
    if (part) assert(before.parts.some(p => p.name === part));
    const {added,replaced,removed,issues,milestones} = preview.report;
    assert.equal(after.blocks, before.blocks + added - removed);
    assert.deepEqual([added + replaced, removed, after.blocks, issues],
                     [task.changed, task.removed, task.blocks, 0], task.title);
    const first = milestones[0];
    if (key === "cottage") assert.deepEqual([first.source, first.linked, first.skipped], [6, 48, 0]);
    if (key === "viaduct") assert.deepEqual(first.after, [[0,16,-6], [155,20,6]]);
    if (key === "waterfront") assert.deepEqual([first.entrances, first.crossings, first.conflicts], [40,12,0]);
  }
  console.log("All three revision targets matched the built Strata engine.");
}
if (process.argv[2]) checkEngine(process.argv[2]).catch(error => {
  console.error(error);
  process.exitCode = 1;
});
