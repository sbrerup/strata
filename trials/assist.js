"use strict";

const protocol = "strata-assist-trial-1";
const tasks = {
  cottage: {
    title: "Gabled Cottage", file: "../examples/Gabled Cottage.strata", select: "Select Roof profile in Parts.",
    request: "Replace spruce stairs with oak stairs across all linked copies. Keep pitch, ridge and facing.",
    manual: "Use Replace with Match all states, then Parts → Review updates. Apply the 48 linked replacements.",
    check: "Inspect all six source stairs and 48 stairs in eight linked copies. Keep nine ridge slabs, the entrance and all other blocks unchanged.",
    changed: 54, removed: 0, blocks: 273
  },
  viaduct: {
    title: "Suncrest Viaduct", file: "../examples/Suncrest Viaduct.strata", select: "Select Road and parapets in Parts.",
    request: "Widen Road and parapets by 2 along Z, repeat center.",
    manual: "Use Build → Resize architecture on Z. Choose Repeat bays, keep the first and last 5 blocks, set Bay width to 1 and New length to 13. Keep the linked section centered.",
    check: "Check width 11 → 13 at X 0–155, Y 16–20, Z −6…6. Walk the centered road. Preserve the independent gate, spire, piers, lantern supports and all ten linked copies.",
    changed: 2310, removed: 594, blocks: 13916
  },
  waterfront: {
    title: "Waterfront", file: "waterfront.strata", select: "Open “Original waterfront” with 113,149 blocks and no extra landmarks. Clear the selection.",
    request: "Raise the quay by three, widen the street from five to nine, increase two floors to three and change spruce roofing to brick.",
    manual: "Use Build → Waterfront district and review its preview.",
    check: "Export site changes. Apply each package once to a fresh copy of the original site. Check the gatehouse and passage at (−12, 2, 0), all 40 entrances and 12 crossings, access, clearances and earthwork. Re-survey for conflicts and outstanding work.",
    changed: 79880, removed: 37031, blocks: 120143
  }
};
const phases = ["revision", "transfer", "verification", "repair"];
const timings = [...phases, "wait"];
const counts = ["changed", "removed", "blocks", "unintended", "errors", "external"];
const checks = ["native", "placed", "verified", "condition"];
const fields = ["builder", "round", "brief", "planner", "setup"];
const nonempty = s => typeof s === "string" && s.trim().length > 0;
const unsigned = n => Number.isSafeInteger(n) && n >= 0;
const method = (round, order) => round % 2 === order % 2 ? "Manual" : "Assist";
const pairKey = r => JSON.stringify([r.builder, r.round, r.brief]);
const delivery = r => phases.reduce((total, key) => total + r[key], 0);
const duration = ms => (ms / 1000).toFixed(2);

function valid(r) {
  return r && nonempty(r.brief) && Object.hasOwn(tasks, r.brief) && unsigned(r.round) && r.round > 0 &&
    [r.id, r.date, r.builder, r.planner, r.setup, r.notes].every(nonempty) &&
    [1, 2].includes(r.order) && r.mode === method(r.round, r.order) &&
    timings.every(k => unsigned(r[k])) && counts.every(k => r[k] === null || unsigned(r[k])) &&
    checks.every(k => typeof r[k] === "boolean") &&
    (r.status === "blocked" || (r.status === "complete" && r.revision > 0 && r.transfer > 0 && r.verification > 0));
}

function verified(r) {
  return r.status === "complete" && checks.every(k => r[k]) && counts.every(k => r[k] !== null);
}
function accurate(r) {
  return verified(r) && !r.errors && !r.unintended && !r.external &&
    ["changed","removed","blocks"].every(k => r[k] === tasks[r.brief][k]);
}
function waterfrontTarget(r) {
  return r.brief === "waterfront" && accurate(r) && r.revision + r.transfer + r.repair < 1200000;
}
function median(values) {
  values.sort((a,b) => a-b);
  const mid = Math.floor(values.length / 2);
  return (values[mid] + values[values.length - 1 - mid]) / 2;
}

function score(rows, key) {
  const relevant = rows.filter(r => r.brief === key);
  if (!relevant.length) return "No runs recorded";
  if (!relevant.every(valid)) return "Invalid record";
  const pairs = new Map();
  for (const run of relevant) {
    const id = pairKey(run);
    if (!pairs.has(id)) pairs.set(id, {});
    const pair = pairs.get(id);
    if (pair[run.mode]) return "Duplicate round. Check the records.";
    pair[run.mode] = run;
  }
  if (relevant.some(r => r.status === "blocked")) return "Open · blocked attempt recorded";
  if (Array.from(pairs.values()).some(p => !p.Manual || !p.Assist)) return "Open · awaiting matched runs";
  if (Array.from(pairs.values()).some(p => p.Manual.setup !== p.Assist.setup) ||
      new Set(relevant.map(r => r.planner)).size !== 1) return "Open · check the choice in Assist and the computer";
  if (!relevant.every(verified)) return "Open · missing evidence or count";
  const first = relevant.filter(r => r.order === 1 && r.mode === "Manual").length;
  if (first * 2 !== pairs.size) return "Open · balance the two starting orders";
  const times = get => ["Manual", "Assist"].map(mode => median(relevant.filter(r => r.mode === mode).map(get)));
  const total = times(delivery), revision = times(r => r.revision);
  const outcome = !relevant.every(accurate) ? "Review accuracy" :
    total[1] < total[0] && revision[1] < revision[0] ? "Assist faster on both measures" : "Speed target unmet";
  const display = values => values.map(duration).join(" / ");
  return outcome + " · " + pairs.size + " pairs · revision " + display(revision) +
    " s · delivery " + display(total) + " s";
}

function merge(existing, payloads) {
  const all = new Map(existing.map(r => [r.id, r]));
  for (const p of payloads) {
    if (p?.protocol !== protocol || p.unit !== "ms" || !Array.isArray(p.runs) || !p.runs.every(valid))
      throw Error("Choose unmodified Assist trial exports.");
    for (const r of p.runs) {
      if (all.has(r.id) && JSON.stringify(all.get(r.id)) !== JSON.stringify(r))
        throw Error("Conflicting records share a run ID.");
      all.set(r.id, r);
    }
  }
  return [...all.values()];
}

function setupPage() {
  const el = id => document.getElementById(id);
  const tell = message => el("status").textContent = message;
  const now = () => Math.round(performance.now());
  let rows = [], run = null, stage = 0, last = 0, paused = false, dirty = false;
  const config = () => {
    const data = Object.fromEntries(fields.map(k => [k, el(k).value.trim()]));
    data.round = Number(data.round);
    return data;
  };
  const time = ms => [Math.floor(ms/3600000), Math.floor(ms/60000)%60, Math.floor(ms/1000)%60]
    .map(n => String(n).padStart(2, "0")).join(":");

  function ready() {
    const data = config(), task = tasks[data.brief];
    const prior = rows.filter(r => pairKey(r) === pairKey(data));
    const order = prior.length + 1;
    const link = document.createElement("a");
    link.href = task.file;
    link.textContent = task.file.split("/").pop();
    el("starter").replaceChildren(link, " · " + task.select);
    el("order").textContent = order > 2 ? "Pair recorded. Choose a new round." :
      "Run " + order + " of 2 · " + method(data.round, order);
    el("start").disabled = order > 2;
    return {data, prior, order, task};
  }

  function tick() {
    if (!run) return;
    const current = paused ? "wait" : phases[stage];
    const times = {...run};
    if (current) times[current] += now() - last;
    el("clock").textContent = time(current ? times[current] : delivery(run));
    el("times").textContent = timings.map(k => k + " " + duration(times[k]) + " s").join("  ·  ");
  }
  function book() {
    const at = now();
    run[paused ? "wait" : phases[stage]] += at - last;
    last = at;
  }
  function controls() {
    const active = run && stage < phases.length;
    el("phase").textContent = !run ? "Ready" : !active ? (run.status === "blocked" ? "Blocked" : "Delivery total")
      : paused ? "Client wait" : ["Revision", "Transfer", "Verification", "Repair and recheck"][stage];
    el("setupFields").disabled = el("start").hidden = el("combine").disabled = Boolean(run);
    el("resultFields").disabled = !run || Boolean(active);
    el("pause").hidden = el("block").hidden = el("advance").hidden = !active;
    el("advance").disabled = paused;
    el("repair").hidden = !active || stage !== 2 || paused;
    el("pause").textContent = paused ? "Resume" : "Client wait";
    el("advance").textContent = ["Start transfer", "Start verification", "Finish without repairs", "Finish run"][stage] || "";
    tick();
  }
  function reset() {
    run = null;
    paused = false;
    stage = 0;
    for (const k of [...counts, "notes"]) el(k).value = "";
    for (const k of checks) el(k).checked = false;
    el("clock").textContent = time(0);
    el("times").textContent = "";
    el("request").hidden = true;
    el("feedback").textContent = "";
    el("target").textContent = "The verification criteria appear with the request.";
    ready();
    controls();
  }
  el("start").onclick = () => {
    const {data, prior, order, task} = ready();
    if (![data.builder, data.setup, data.planner].every(nonempty) || !unsigned(data.round) || !data.round)
      return tell("Enter the builder code, a positive round number, the choice in Assist and the computer.");
    if (order > 2 || prior.some(r => r.order !== 1 || r.setup !== data.setup || r.planner !== data.planner))
      return tell("Use the same choice in Assist and the same computer as in the first run.");
    run = {...data, id: Date.now() + "-" + Math.random().toString(36).slice(2),
      date: new Date().toISOString(), order, mode: method(data.round, order), status: "complete",
      ...Object.fromEntries(timings.map(k => [k, 0]))};
    last = now();
    el("request").hidden = false;
    el("request").textContent = task.request + " " +
      (run.mode === "Manual" ? task.manual : "Use the request above in Assist. Inspect the proposal before applying.");
    el("target").textContent = task.check + " Expected counts · " + task.changed + " added or replaced · " +
      task.removed + " removed · " + task.blocks + " final blocks.";
    tell("");
    controls();
  };
  el("advance").onclick = () => { book(); stage += stage === 2 ? 2 : 1; controls(); };
  el("repair").onclick = () => { book(); stage = 3; controls(); };
  el("pause").onclick = () => { book(); paused = !paused; controls(); };
  el("block").onclick = () => {
    book(); run.status = "blocked"; stage = 4; paused = false; controls();
    tell("Describe the blocker in the evidence field and record the attempt.");
  };
  el("save").onclick = () => {
    const record = {...run, notes: el("notes").value.trim()};
    for (const k of checks) record[k] = el(k).checked;
    for (const k of counts) {
      if (!el(k).checkValidity()) return el(k).reportValidity();
      record[k] = el(k).value === "" ? null : Number(el(k).value);
    }
    if (!valid(record)) {
      el("feedback").textContent = "Record evidence or a blocker. Complete runs need all three timed stages.";
      return;
    }
    rows.push(record);
    dirty = true;
    reset(); show();
    tell("Run recorded. Export JSON to keep this session.");
  };
  function show() {
    el("results").replaceChildren();
    for (const [key, task] of Object.entries(tasks)) {
      const row = el("results").insertRow();
      const heading = document.createElement("th");
      heading.textContent = task.title;
      row.append(heading);
      const cell = row.insertCell();
      cell.textContent = score(rows, key);
      if (key === "waterfront" && rows.some(r => r.brief === key)) {
        const attempts = ["Manual","Assist"].map(mode => {
          const list = rows.filter(r => r.brief === key && r.mode === mode);
          return mode + " " + (list.length ? list.filter(waterfrontTarget).length + "/" + list.length : "—");
        });
        cell.textContent += " · Verified under 20 min · " + attempts.join(" · ");
      }
    }
    el("records").replaceChildren();
    for (const r of rows) {
      const item = document.createElement("li");
      const status = r.status === "blocked" ? "blocked" : !verified(r) ? "missing evidence" :
        accurate(r) ? "verified" : "review accuracy";
      item.textContent = [tasks[r.brief].title, r.builder, "round " + r.round, r.mode, status,
        duration(delivery(r)) + " s total", duration(r.repair) + " s repair", duration(r.wait) + " s wait", r.notes].join(" · ");
      el("records").append(item);
    }
    el("download").disabled = !rows.length;
  }
  el("download").onclick = () => {
    const a = document.createElement("a");
    const text = JSON.stringify({protocol, unit: "ms", runs: rows}, null, 2);
    a.href = URL.createObjectURL(new Blob([text], {type: "application/json"}));
    a.download = "strata-assist-trials.json";
    document.body.append(a); a.click(); a.remove();
    setTimeout(() => URL.revokeObjectURL(a.href), 2000);
    dirty = false;
  };
  el("combine").onchange = async () => {
    try {
      const files = [];
      for (const file of el("combine").files) {
        if (file.size > 5000000) throw Error("Use files up to 5 MB.");
        files.push(JSON.parse(await file.text()));
      }
      if (run) throw Error("Finish the current run first.");
      rows = merge(rows, files);
      ready(); show(); tell("Exports combined.");
    } catch (error) {
      tell(error instanceof SyntaxError ? "Invalid JSON export." : error.message);
    }
    el("combine").value = "";
  };
  for (const [key, task] of Object.entries(tasks)) el("brief").add(new Option(task.title, key));
  for (const k of ["brief","builder","round"]) el(k).oninput = ready;
  window.addEventListener("beforeunload", e => {
    if (run || dirty) { e.preventDefault(); e.returnValue = ""; }
  });
  reset(); show();
  setInterval(tick, 250);
}

if (typeof module !== "undefined") module.exports = {tasks, method, delivery, valid, score, merge, waterfrontTarget};
else setupPage();
