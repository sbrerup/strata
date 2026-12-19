"use strict";
const el=id=>document.getElementById(id);
const runs=[];
const options=["brief","tool","builder","pair","order","setup"];
const measures=["creativeEdits","unintended","errors"];
let current=null,stage=-1,since=0,waiting=false,dirty=false;
const now=()=>performance.now();
const format=secs=>[Math.floor(secs/3600),Math.floor(secs/60)%60,Math.floor(secs)%60].map(n=>String(n).padStart(2,"0")).join(":");
const tell=message=>el("status").textContent=message;
const brief=()=>el("brief").value;
function refreshBrief(){
  const key=brief();
  el("briefText").textContent=briefs[key][1];
  el("assets").textContent=key+".strata   ·   "+key+"-site.bp   ·   "+key+"-site.litematic";
  el("reveal").hidden=true;
  el("start").textContent=key==="waterfront"?"Reveal revision and start":"Start planning";
  el("tool").disabled=key==="waterfront";
  if(el("tool").disabled)el("tool").value="Strata";
}
function book(){
  const t=now();
  current[waiting?"wait":keys[stage]]+=(t-since)/1000;
  since=t;
}
function tick(){
  if(!current)return;
  const seconds=(now()-since)/1000;
  const complete=stage===steps.length;
  const title=waiting?"Client wait":complete?"Finished":steps[stage];
  el("phase").textContent=title;
  el("clock").textContent=format(complete?elapsed(current):current[waiting?"wait":keys[stage]]+seconds);
  el("times").textContent=keys.map((k,i)=>steps[i]+" "+format(current[k]+(stage===i&&!waiting?seconds:0))).join("   ·   ");
  el("log").textContent=current.log.join("   /   ");
}
function stageControls(){
  const end=stage>=steps.length;
  if(stage===2){el("reveal").textContent=briefs[brief()][2];el("reveal").hidden=false;}
  el("advance").disabled=end||waiting;
  el("advance").textContent=stage===1?"Reveal revision":stage>=5?"Finish run":"Start "+steps[stage+1].toLowerCase();
  el("pause").textContent=waiting?"Resume work":"Client wait";
  el("pause").disabled=el("switch").disabled=el("stop").disabled=end;
  el("save").disabled=!end;
  tick();
}
function reset(){
  current=null;stage=-1;
  el("advance").textContent="Next stage";el("pause").textContent="Client wait";
  for(const name of options)el(name).disabled=false;
  for(const name of ["advance","pause","switch","stop","save"])el(name).disabled=true;
  for(const name of [...measures,"notes"])el(name).value="";
  el("start").disabled=false;el("verified").checked=false;
  el("phase").textContent="Ready";el("clock").textContent="00:00:00";
  el("times").textContent="";el("log").textContent="";
  refreshBrief();
}
el("start").onclick=()=>{
  const values=Object.fromEntries(options.map(k=>[k,el(k).value.trim()]));
  if(options.some(k=>!values[k]))return tell("Enter the builder code, pair ID and setup first.");
  for(const key of options)el(key).disabled=true;
  el("start").disabled=true;
  current={id:Date.now()+"-"+Math.random().toString(36).slice(2),date:new Date().toISOString(),...values,order:Number(values.order),
    status:"complete",...Object.fromEntries(keys.map(k=>[k,0])),wait:0,switches:0,log:[]};
  tell("");stage=brief()==="waterfront"?2:0;since=now();waiting=false;stageControls();
};
el("advance").onclick=()=>{book();stage++;stageControls();};
el("pause").onclick=()=>{book();waiting=!waiting;stageControls();};
el("switch").onclick=()=>{
  const reason=prompt("Which tool did you switch to, and why?");
  if(!reason?.trim())return;
  current.switches++;
  current.log.push(steps[stage]+" · "+reason.trim());
  tick();
};
el("stop").onclick=()=>{
  const reason=prompt("Describe what prevented completion.");
  if(!reason?.trim())return;
  book();current.status="blocked";current.log.push(steps[stage]+" · Blocked · "+reason);
  stage=steps.length;waiting=false;stageControls();
};
el("save").onclick=()=>{
  const row={...current,verified:el("verified").checked,notes:el("notes").value.trim()};
  for(const name of measures){
    if(el(name).value==="" && row.status==="complete" && row.verified)
      return tell("Enter the three verified counts, including zeros.");
    row[name]=el(name).value===""?null:Number(el(name).value);
  }
  for(const key of [...keys,"wait"])row[key]=Math.round(row[key]*1000)/1000;
  if(!row.notes)return tell("Add verification notes or the reason this run was blocked.");
  if(!validTrial(row))return tell("Check the counts and record revision and verification time.");
  runs.push(row);dirty=true;reset();show();tell("Run added. Export JSON to keep this session.");
};
function show(){
  el("results").replaceChildren();
  for(const key of Object.keys(briefs)){
    const row=el("results").insertRow();
    const cell=document.createElement("th");row.append(cell);
    cell.textContent=briefs[key][0];
    row.insertCell().textContent=score(runs,key);
  }
  el("records").replaceChildren();
  for(const row of runs){
    const line=document.createElement("li");
    line.textContent=[row.builder,row.pair,briefs[row.brief][0],row.tool,format(elapsed(row)),row.status,row.notes].join(" · ");
    el("records").append(line);
  }
}
function download(name,data,type){
  const a=document.createElement("a");a.href=URL.createObjectURL(new Blob([data],{type}));a.download=name;
  document.body.append(a);a.click();a.remove();setTimeout(()=>URL.revokeObjectURL(a.href),2000);
}
el("json").onclick=()=>{download("strata-trials.json",JSON.stringify(runs,null,2),"application/json");dirty=false;};
el("csv").onclick=()=>{
  const headings=["id","date",...options,"status",...keys,"delivery","wait","switches","log",...measures,"verified","notes"];
  const escape=value=>{
    const text=String(value??"");return '"'+(/^[\s]*[=+@-]/.test(text)?"'":"")+text.replaceAll('"','""')+'"';
  };
  const rows=runs.map(r=>headings.map(key=>escape(key==="delivery"?elapsed(r):r[key])).join(","));
  download("strata-trials.csv",[headings.join(","),...rows].join("\r\n")+"\r\n","text/csv;charset=utf-8");
};
el("import").onchange=async()=>{
  try{
    const additions=[];
    for(const file of el("import").files){
      if(file.size>5000000)throw Error();
      const items=JSON.parse(await file.text());
      if(!Array.isArray(items) || items.some(r=>!validTrial(r) || typeof r.id!=="string" || !r.id.trim() ||
        !Array.isArray(r.log) || r.log.some(s=>typeof s!=="string") || typeof r.notes!=="string" || !r.notes.trim()))throw Error();
      for(const row of items){
        const prior=[...runs,...additions].find(r=>r.id===row.id);
        if(!prior)additions.push(row);
        else if(JSON.stringify(prior)!==JSON.stringify(row))throw Error("conflict");
      }
    }
    runs.push(...additions);show();tell("Imported "+additions.length+" new runs.");
  }catch(error){tell(error.message==="conflict"?"One run ID has two different records. Import canceled.":"Choose unmodified JSON exports under 5 MB.");}
  el("import").value="";
};
for(const [key,data] of Object.entries(briefs))el("brief").add(new Option(data[0],key));
el("brief").onchange=refreshBrief;
window.addEventListener("beforeunload",event=>{if(current||dirty){event.preventDefault();event.returnValue="";}});
reset();show();setInterval(tick,250);
