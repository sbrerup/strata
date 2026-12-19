"use strict";
const steps = ["Planning", "Draft", "Revision", "Transfer", "Verification", "Repair"];
const keys = ["planning","draft","revision","transfer","verification","repair"];
const briefs = {
  cottage: ["Gabled cottage","Build an 11 × 9 cottage with its entrance facing the gravel approach. Include an interior staircase, a working door, two windows, an overhanging pitched roof, a chest and a lantern.","Widen the cottage to 19 blocks. Keep the entrance, stair, stored items and roof overhang. Change the roof timber."],
  courtyard: ["Terraced courtyard","Fit four matching wings around a courtyard on the stepped site. Connect the terraces with a curved rising entrance. Keep the monument at X 21–26, Y 64–70, Z 39–44.","Widen all matching windows by one block and raise the approach by two. Keep one corner distinct and preserve the monument and all usable connections."],
  bridge: ["Occupied crossing","Span the 156-block site with a walkable bridge of twelve bays and a distinctive gate. Start at the minimum corner (0, 61, 0). The strip at X 27–33, Y 61, Z 6 is protected. Account for the rest of the occupied dirt strip.","Widen the walking surface by two blocks and change the pier material. Preserve the gate, clear route and protected strip. Issue only the changes."],
  shop: ["Furnished shop","Fit out both halves of a shop inside the timber shell. Keep the floor. Include a sign reading “West gate”, a patterned banner, a chest holding 12 diamonds, an armor stand and a display. Supply lighting.","Change the interior timber and rotate and duplicate one furnished section. Verify both inventories, text, patterns, attachment points, facing and object counts."],
  waterfront: ["Forty-building waterfront","Open the approved waterfront. Have a separate verifier ready to apply the package to an untouched site copy. Start the revision timer when the brief is revealed.","Raise the quay by three, widen the main street from five to nine, increase two floors to three and change spruce roofing to brick. Preserve the historic gatehouse, review all 40 entrances and 12 crossings, resolve conflicts and issue reviewed changes."],
};
function elapsed(t) { return Math.round(keys.reduce((n,k)=>n+t[k],0)*1000)/1000; }
function median(list) {
  const values = [...list].sort((a,b)=>a-b);
  if (!values.length) return null;
  const i = Math.floor(values.length/2);
  return (values[i]+values[values.length-1-i])/2;
}
function validTrial(r) {
  return r && Object.hasOwn(briefs,r.brief) && ["Strata","Creative"].includes(r.tool)
    && ["complete","blocked"].includes(r.status) && [r.builder,r.pair,r.setup,r.date].every(s=>typeof s==="string"&&s.trim())
    && [1,2].includes(r.order) && [...keys,"wait"].every(k=>Number.isFinite(r[k]) && r[k]>=0)
    && Number.isSafeInteger(r.switches) && r.switches>=0
    && ["errors","unintended","creativeEdits"].every(k=>(Number.isSafeInteger(r[k]) && r[k]>=0)
      || (r[k]===null && (r.status==="blocked" || !r.verified)))
    && typeof r.verified==="boolean" && (r.status==="blocked" || (r.revision>0 && r.verification>0));
}
function score(rows,key) {
  const runs=rows.filter(r=>r.brief===key && validTrial(r));
  const safe=r=>r.verified && r.unintended===0 && r.creativeEdits===0;
  if (key==="waterfront") {
    const attempts=runs.filter(r=>r.tool==="Strata");
    const passes=attempts.filter(r=>r.status==="complete" && safe(r) && !r.errors && Math.round((r.revision+r.transfer+r.repair)*1000)<1200000);
    return attempts.length ? passes.length+" / "+attempts.length+" verified under 20 min" : "Open";
  }
  if (!runs.length) return "Open";
  if (runs.some(r=>r.status==="blocked")) return "Blocked trial recorded";
  const pairs=new Map();
  for(const r of runs) {
    const id=JSON.stringify([r.builder,r.pair]);
    if(!pairs.has(id)) pairs.set(id,{});
    const p=pairs.get(id);
    if(p[r.tool])return "Duplicate pair ID";
    p[r.tool]=r;
  }
  const both=[...pairs.values()];
  if(both.some(p=>!p.Strata||!p.Creative||p.Strata.order===p.Creative.order))return "Awaiting matched runs";
  if(both.some(p=>!p.Strata.verified||!p.Creative.verified))return "Awaiting verification";
  if(new Set(both.map(p=>p.Strata.order)).size<2)return "Reverse tool order on another pair";
  const stats=tool=>[median(both.map(p=>elapsed(p[tool]))),median(both.map(p=>p[tool].revision))];
  const a=stats("Strata"),b=stats("Creative");
  const pass=both.every(p=>safe(p.Strata) && p.Strata.errors<=p.Creative.errors) && a[0]<b[0] && a[1]<b[1];
  return (pass?"Pass":"Review")+" · "+both.length+" pairs · delivery "+a[0].toFixed(2)+" / "+b[0].toFixed(2)+" s · revision "+a[1].toFixed(2)+" / "+b[1].toFixed(2)+" s";
}
if (typeof module!=="undefined") module.exports={briefs,score,validTrial,elapsed};
