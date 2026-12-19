"use strict";
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");
const {briefs, score, validTrial, elapsed} = require("../trials/scoring.js");
const read = file => fs.readFileSync(path.join(__dirname, "../trials", file), "utf8");

const run = {
  id: "fake", builder: "B01", tool: "Strata", order: 1, pair: "1", setup: "fixture",
  date: "2026-01-01T10:00:00Z", brief: "bridge", status: "complete", notes: "synthetic", log: [],
  planning: 1, draft: 2, revision: 3, transfer: 4, verification: 5, repair: 0,
  errors: 0, unintended: 0, creativeEdits: 0, switches: 0, wait: 60, verified: true,
};
assert(validTrial(run));
assert.equal(elapsed(run), 15);
assert.equal(elapsed({...run, verification: 0.1, repair: 0.2}), 10.3);
assert.equal(score([], "bridge"), "Open");
assert.match(score([run], "bridge"), /matched/);
const second = {...run, id: "second", tool: "Creative", order: 2, revision: 10, creativeEdits: 123};
assert.match(score([run, second], "bridge"), /Reverse/);
const runs = [run, second, {...run, id: "third", pair: "2", order: 2},
              {...second, id: "fourth", pair: "2", order: 1}];
assert.match(score(runs, "bridge"), /^Pass/);
const changeFirst = fields => score([{...run, ...fields}, ...runs.slice(1)], "bridge");
for (const k of ["creativeEdits", "unintended", "errors", "revision", "transfer"])
  assert.match(changeFirst({[k]: 33}), /^Review/);
assert.match(changeFirst({revision: 17}), /^Review/); // Median revision ties.
assert.match(changeFirst({builder: "B02"}), /matched/);
assert.match(changeFirst({order: 2}), /matched/);
assert.match(changeFirst({verified: false}), /verification/);
assert.match(changeFirst({verified: false, unintended: null, errors: null}), /verification/);
assert.match(changeFirst({status: "blocked"}), /Blocked/);
assert.match(score([...runs, {...run, id: "extra"}], "bridge"), /Duplicate/);
for (const invalid of [{errors: -1}, {errors: 0.1}, {errors: null}, {revision: 0}, {verification: 0},
                       {planning: Infinity}, {setup: "  "}, {order: 3}, {brief: "constructor"}])
  assert(!validTrial({...run, ...invalid}));

const waterfront = {...run, brief: "waterfront", planning: 0, draft: 0, revision: 1195, verification: 90};
assert.match(score([waterfront], "waterfront"), /^1 \/ 1/);
for (const fields of [{repair: 1}, {verified: false}, {status: "blocked"}, {errors: 1}, {unintended: 1},
                      {creativeEdits: 1}, {revision: 1198.4, transfer: 1.4, repair: 0.4}])
  assert.match(score([{...waterfront, ...fields}], "waterfront"), /^0 \/ 1/);
assert.match(score([{...waterfront, repair: 0.999}], "waterfront"), /^1 \/ 1/);

// Execute the same classic scripts, in HTML order, against a tiny offline DOM.
// Drive only public controls and inspect rendered fields and downloaded files.
function page() {
  const html = read("START.html");
  const controls = {}, downloads = {}, listeners = {}, prompts = [];
  let milliseconds = 0, tick;
  function element() {
    return {
      value: "", textContent: "", children: [], disabled: false, hidden: false, checked: false,
      add(option) { if (!this.children.length) this.value = option.value; this.append(option); },
      replaceChildren() { this.children = []; },
      append(child) { this.children.push(child); },
      insertRow() { const row = element(); this.append(row); return row; },
      insertCell() { return this.insertRow(); },
      click() {
        assert(!this.disabled, "Unexpected disabled button " + this.textContent);
        if (this.download) downloads[this.download] = this.href;
        else this.onclick();
      },
      remove() {},
    };
  }
  for (const [, id, attrs] of html.matchAll(/\bid="([^"]+)"([^>]*)>/g))
    controls[id] = {...element(), disabled: attrs.includes("disabled"), hidden: attrs.includes("hidden")};
  for (const [, id, options] of html.matchAll(/<select id="(\w+)">(.+?)<\/select>/g))
    controls[id].value = options.match(/<option value="([^"]+)"/)?.[1] ?? options.match(/<option>([^<]+)/)[1];
  const context = vm.createContext({
    document: {getElementById: name => controls[name], createElement: element, body: element()},
    window: {addEventListener: (key, fn) => { listeners[key] = fn; }},
    Option: class { constructor(text, value) { this.text = text; this.value = value; } },
    performance: {now: () => milliseconds},
    setInterval: fn => { tick = fn; }, setTimeout: () => {},
    prompt: () => prompts.shift(), Blob: class { constructor(parts) { this.text = parts.join(""); } },
    URL: {createObjectURL: blob => blob.text},
  });
  for (const [, script] of html.matchAll(/<script src="([^"]+)"/g))
    vm.runInContext(read(script), context, {filename: script});
  const c = controls;
  assert.equal(c.brief.children.length, Object.keys(briefs).length);
  assert.equal(c.results.children.length, Object.keys(briefs).length);
  for (const key of Object.keys(briefs))
    for (const suffix of [".strata", "-site.bp", "-site.litematic"])
      assert(fs.statSync(path.join(__dirname, "../trials", key + suffix)).size > 0);
  return {
    c, downloads, prompts,
    prepare(brief) {
      c.brief.value = brief;
      c.brief.onchange();
      c.builder.value = run.builder;
      c.pair.value = run.pair;
      c.setup.value = run.setup;
    },
    spend(ms) { milliseconds += ms; tick(); },
    records() { c.json.click(); return JSON.parse(downloads["strata-trials.json"]); },
    async combine(...exports) {
      c.import.files = exports.map(items => ({size: 100, text: async () => JSON.stringify(items)}));
      await c.import.onchange();
    },
    warnsOnClose() {
      let warning = false;
      listeners.beforeunload({preventDefault: () => { warning = true; }});
      return warning;
    },
  };
}

async function exerciseTimer() {
  const p = page(), {c} = p;
  c.start.click();
  assert(!c.start.disabled && c.advance.disabled && !p.warnsOnClose());
  p.prepare("bridge");
  c.start.click();
  assert(c.start.disabled && c.reveal.hidden && p.warnsOnClose());
  p.spend(1000);
  c.advance.click();
  p.spend(2000);
  c.pause.click();
  p.spend(60000);
  assert(c.advance.disabled && c.clock.textContent === "00:01:00");
  c.pause.click();
  c.advance.click();
  assert(!c.reveal.hidden && c.reveal.textContent === briefs.bridge[2]);
  p.prompts.push("", "Viewer check");
  c.switch.click();
  c.switch.click();
  for (const ms of [3000, 4000, 5000, 0]) { p.spend(ms); c.advance.click(); }
  assert(c.advance.disabled && !c.save.disabled && c.clock.textContent === "00:00:15");
  c.notes.value = '=check "west", again';
  c.verified.checked = true;
  c.save.click();
  assert.equal(c.records.children.length, 0, "Verified results require explicit counts");
  c.creativeEdits.value = c.errors.value = c.unintended.value = "0";
  c.save.click();
  assert(c.reveal.hidden && !c.start.disabled && p.warnsOnClose());
  assert.equal(c.advance.textContent, "Next stage");
  c.csv.click();
  const csv = p.downloads["strata-trials.csv"];
  assert.equal(csv.split("\r\n")[0], read("results.csv").trim());
  assert(csv.includes(`"'=check ""west"", again"`), "CSV quotes and formula guard");
  const [record] = p.records();
  assert.equal(elapsed(record), 15);
  assert.equal(record.wait, 60);
  assert.equal(record.switches, 1);
  assert.match(record.log[0], /Revision.*Viewer check/);
  assert.equal(record.notes, '=check "west", again');
  assert(!p.warnsOnClose());

  c.tool.value = "Creative";
  p.prepare("waterfront");
  assert(c.tool.disabled && c.tool.value === "Strata");
  c.start.click();
  assert(!c.reveal.hidden && c.reveal.textContent === briefs.waterfront[2]);
  for (const ms of [1198400, 1400, 90000, 400]) { p.spend(ms); c.advance.click(); }
  c.notes.value = "Checked";
  c.verified.checked = true;
  c.creativeEdits.value = c.errors.value = c.unintended.value = "0";
  c.save.click();
  const timed = p.records()[1];
  assert.equal(timed.revision, 1198.4);
  assert.match(score([timed], "waterfront"), /^0 \/ 1/);

  p.prepare("shop");
  assert(!c.tool.disabled);
  c.start.click();
  p.prompts.push("Missing assets");
  c.stop.click();
  c.notes.value = "Unable to verify";
  c.save.click();
  const saved = p.records();
  assert.equal(saved[2].status, "blocked");
  assert.equal(saved[2].errors, null);
  assert.match(saved[2].log[0], /Missing assets/);
  const reopened = page();
  await reopened.combine(saved, saved);
  assert.deepEqual(reopened.records(), saved, "Combining repeated exports keeps one copy");
  for (const bad of [{id: ""}, {id: "bad", notes: ""}, {id: "bad", log: [0]}, {notes: "Conflicting copy"}]) {
    await reopened.combine([run], [{...record, ...bad}]);
    assert.deepEqual(reopened.records(), saved, "A failed multi-file import adds no partial records");
  }
}

exerciseTimer().then(() => console.log("Trial scoring, timer and offline exports passed with synthetic fixtures."));
