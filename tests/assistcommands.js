"use strict";

// Deterministic command-language regression set. The cases are public and
// used during development. They do not measure performance on unseen language.
// Usage: node tests/assistcommands.js [path/to/strata]
const assert = require("node:assert/strict");
const path = require("node:path");
const {session} = require("./mcpclient");
const {tasks} = require("../trials/assist");

const suite = {
  cottage: [
    ["Make the whole roof lighter. Keep the ridge and pitch.", {replaced:54,to:"oak_stairs"}],
    [tasks.cottage.request, {replaced:54,to:"oak_stairs"}],
    ["Lighten the whole Roof profile", {replaced:54,to:"oak_stairs"}],
    ["Swap spruce stairs for birch stairs in the roof source only", {replaced:6,to:"birch_stairs"}],
    ["Change the roof to dark oak across all copies", {replaced:54,to:"dark_oak_stairs"}],
    ["Check the roof", {checked:7,inspection:true}],
    ["Do not change the roof", null],
    ["Replace spruce stairs with green wool", null]
  ],
  viaduct: [
    [tasks.viaduct.request, {blocks:13916,removed:594,replaced:1144}],
    ["Widen the road by two along Z, repeat the centre", {blocks:13916,removed:594,replaced:1144}],
    ["Inspect the spire", {checked:468,inspection:true}]
  ],
  waterfront: [
    ["Can I reach A1 without doors?", {reachable:false,obstacle:[5,1,5],inspection:true}],
    [tasks.waterfront.request, {blocks:120143,removed:37031,replaced:35855}]
  ],
  blank: [
    ["Build a 17 x 12 x 11 Nordic house with seed 42", {kind:"house",style:"nordic",seed:42,added:682}],
    ["Show three Japanese castle designs", {kind:"castle",style:"japanese",options:3}],
    ["Draw a hollow box of stone from -4,0,-3 to 4,5,3", {added:238,shape:"box",hollow:true}],
    ["Place a sea lantern at 1,3,2", {added:1,block:"sea_lantern",extent:[[1,3,2],[1,3,2]]}],
    ["Draw a glass line from -5,2,0 to 4,7,-4", {added:10,shape:"line"}],
    ["Create an ellipsoid of glass from -2,-2,-2 to 2,2,2", {added:81,shape:"ellipsoid"}],
    ["Draw a stone cylinder from -2,0,-2 to 2,4,2 then check the build", {added:105,shape:"cylinder",steps:2}],
    ["Make a sphere", null],
    ["Place a command block at 1,2,3", null],
    ["Build a house with a garden", {kind:"house",steps:3,added:1170}]
  ]
};

// A location on a roof and the direction a stair faces have different
// meanings. Reject unsupported restrictions rather than dropping them.
async function swapScopes() {
  const scoped = [
    ["Replace only the west-facing spruce stairs with oak stairs in the whole roof.", "west", "oak", 27],
    ["Replace all spruce_stairs[facing=east] with oak_stairs", "east", "oak", 27],
    ["Replace spruce stairs facing west with birch stairs across all linked copies", "west", "birch", 27],
    ["Use oak stairs for just the west-facing spruce stairs on the whole roof", "west", "oak", 27],
    ["Change the west-facing spruce stairs to oak stairs in the roof source only", "west", "oak", 3],
    ["Swap the east-facing spruce stairs for birch stairs across all eight linked copies", "east", "birch", 27]
  ];
  const refused = [
    "Replace the east side of the roof with oak stairs across all copies",
    "Replace the lowest row of spruce stairs with oak stairs on the whole roof",
    "Change every other spruce stair to oak stairs on the roof",
    "Change the whole roof to oak, leaving the western slope alone",
    "Replace all top-half spruce stairs with birch stairs",
    "Replace spruce stairs with oak stairs facing north in all copies",
    "Swap the spruce stairs for birch stairs on the whole roof except the top",
    "Replace spruce_stairs with oak_stairs[facing=west] in the whole roof",
    "Replace only the waterlogged spruce stairs with oak stairs across all linked copies",
    "Replace each bottom slab with spruce on the whole roof",
    "Replace all spruce stairs at y=5 with oak stairs",
    "Replace all spruce stairs with oak planks",
    "Replace all spruce stairs with oak and birch stairs",
    "Replace the spruce stairs with oak stairs across three linked copies",
    "Replace all west-facing east-facing spruce stairs with oak stairs",
    "Replace all east-facing spruce_stairs[facing=west] with oak stairs",
    "Replace all spruce stairs with oak stairs but preserve the west-facing stairs"
  ];
  await session([path.resolve(__dirname,"../trials",tasks.cottage.file)],async ({tool})=>{
    let proposal_id;
    for (const [prompt,dir,wood,count] of scoped) {
      const {plan,report,proposal_id:id} = await tool("preview_changes",{prompt});
      proposal_id = id;
      assert.equal(plan.steps[0].from,"spruce_stairs[facing="+dir+"]",prompt);
      assert.deepEqual([report.replaced, report.blocks, report.issues],[count,273,0],prompt);
      const {cells,total} = await tool("read_region",{proposal_id,changes:true,limit:64});
      assert.equal(total,count);
      assert.equal(cells.length,count);
      for (const {before,after,at:[x,y,z]} of cells) {
        assert.equal(before,plan.steps[0].from);
        assert.equal(after,wood+"_stairs[facing="+dir+"]");
        assert.equal(y,5+Math.min(x,6-x));
        if (count===3) assert.equal(z,0);
      }
    }
    for (const prompt of refused) {
      await tool("preview_changes",{prompt},true);
      assert.equal((await tool("inspect_project",{summary:true})).pending_proposal_id,proposal_id,prompt);
    }
    await tool("query_selection",{part:"Roof profile"});
    const selected = await tool("preview_changes",{prompt:"Replace all spruce stairs in the selection with oak stairs"});
    assert.equal(selected.report.replaced,6);
    const across = await tool("preview_changes",{prompt:"Replace all west-facing spruce stairs with oak stairs in the whole project"});
    assert.equal(across.report.replaced,27);
  });
  console.log(scoped.length+" state filters, "+refused.length+" expected refusals and two selection scopes passed.");
}

async function run() {
  let supported = 0, refused = 0;
  for (const [name,requests] of Object.entries(suite)) {
    const file = tasks[name]?.file;
    await session(file ? [path.resolve(__dirname,"../trials",file)] : [],async ({tool}) => {
      const initial = await tool("inspect_project",{summary:true});
      let pending;
      for (const [prompt,expected] of requests) {
        const response = await tool("preview_changes",{prompt}, !expected);
        if (!expected) {
          refused++;
        } else {
          const values = {...response.plan?.steps[0],...response.report,...response,
                          options:response.options?.length,steps:response.plan?.steps.length};
          for (const [k,v] of Object.entries(expected)) assert.deepEqual(values[k],v,prompt+" → "+k);
          if (!expected.inspection) {
            assert.equal(values.issues,0,prompt);
            pending = response.proposal_id;
            if (name === "cottage") {
              assert.equal(values.added+values.removed,0);
              assert.equal(values.milestones[0].skipped,0);
              const draft = {proposal_id:pending};
              const cells = (await tool("read_region",{...draft,block:values.to,limit:64})).cells;
              assert.equal(cells.length,values.replaced);
              for (const {state,at:[x,y]} of cells) {
                assert.equal(y,5+Math.min(x,6-x));
                assert(state.includes(x < 3 ? "facing=east" : "facing=west"));
              }
              const ridge = await tool("read_region",{...draft,area:[[3,8,0],[3,8,8]],block:"oak_slab"});
              assert.equal(ridge.total,9);
            }
          }
          supported++;
        }
        const current = await tool("inspect_project",{summary:true});
        assert.equal(current.pending_proposal_id,pending,"questions and refusals preserve the draft");
        assert.deepEqual([current.blocks,current.bounds],[initial.blocks,initial.bounds],"unchanged source");
      }
    });
  }
  console.log(supported+" offline commands and "+refused+" expected refusals passed.");
  await swapScopes();
}
run().catch(error => {console.error(error);process.exitCode = 1;});
