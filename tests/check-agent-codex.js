"use strict";

// Optional client compatibility test. There is deliberately no account/read,
// login or turn/start. Both threads and all settings live in a scratch profile.
// Usage: node tests/check-agent-codex.js [path/to/strata] [path/to/codex] [--live]
// --live is for Linux and needs an open editor. Use the test program that has one
// without a window:
//   cargo build --release -p strata-assist --example window
//   node tests/check-agent-codex.js ./target/release/examples/window --live
const assert = require("node:assert/strict");
const {execFileSync,spawn} = require("node:child_process");
const {once} = require("node:events");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const {createInterface} = require("node:readline");
const {program} = require("./mcpclient");

async function check(root) {
  const live = process.argv.includes("--live");
  const [strata,exe] = process.argv.slice(2).filter(s=>s!=="--live");
  const binary = program(strata);
  const codex = exe ? path.resolve(exe) : process.env.STRATA_CODEX_BIN || "codex";
  const cottage = path.join(__dirname, "../examples/Gabled Cottage.strata");
  const plan = JSON.parse(fs.readFileSync(path.join(__dirname, "../examples/Oak Roof.plan.json")));
  const home = path.join(root,"profile"), work = path.join(root,"work");
  fs.mkdirSync(home);
  fs.mkdirSync(work);
  const env = {HOME:root,CODEX_HOME:home,PATH:process.env.PATH,OTEL_SDK_DISABLED:"true"};
  fs.writeFileSync(path.join(home,"config.toml"), [
    "[mcp_servers.strata]", "command = " + JSON.stringify(binary),
    "args = " + JSON.stringify(["--mcp","--compact",cottage]), ""
  ].join("\n"));
  if (live) {
    // Verify the exact GUI command, then call the executable directly
    // with an isolated home. Do not pass generated text to a shell.
    const options = {cwd:work,env,timeout:10000};
    const setup = JSON.parse(execFileSync(binary,["--agent","help","editor"],options));
    const {command,args} = setup.mcp_config.mcpServers.strata;
    assert.equal(command,fs.realpathSync(binary));
    assert.deepEqual(args,["--mcp","--compact","--editor"]);
    assert.equal(setup.codex_setup,"codex mcp add strata_editor -- '" +
                 command.replaceAll("'","'\\''") + "' " + args.join(" "));
    execFileSync(codex,["mcp","add","strata_editor","--",command,...args],options);
    assert(fs.readFileSync(path.join(home,"config.toml"),"utf8").includes("mcp_servers.strata_editor"));
  }
  const args = ["app-server","--listen","stdio://","-c",'model_provider="openai"',
                "-c",'web_search="disabled"',"-c","analytics.enabled=false"];
  for (const flag of ["hooks","plugins","apps","shell_tool","unified_exec"])
    args.push("--disable",flag);
  const proc = spawn(codex,args,{cwd:work,timeout:30000,env});
  await once(proc,"spawn");
  const done = once(proc,"close");
  let errors = "", id = 0;
  proc.stderr.setEncoding("utf8").on("data",chunk => errors=(errors+chunk).slice(-2000));
  const lines = createInterface({input:proc.stdout})[Symbol.asyncIterator]();
  async function rpc(method,params) {
    proc.stdin.write(JSON.stringify({id:++id,method,params})+"\n");
    for (;;) {
      const line = await lines.next();
      assert(!line.done,"Codex exited during "+method+" "+errors);
      const result = JSON.parse(line.value);
      if (result.id === undefined) continue;
      assert.equal(result.id,id,"unexpected server request");
      assert(!result.error,method+" "+JSON.stringify(result.error));
      return result.result;
    }
  }
  try {
    await rpc("initialize",{clientInfo:{name:"strata_check",version:"2.0"},
                            capabilities:{experimentalApi:true}});
    proc.stdin.write(JSON.stringify({method:"initialized",params:{}})+"\n");
    const config = {cwd:work,ephemeral:true,sandbox:"read-only",approvalPolicy:"never",modelProvider:"openai"};
    const {thread} = await rpc("thread/start",config);
    assert(thread.ephemeral);
    const target = {threadId:thread.id,serverName:"strata"};
    const {data} = await rpc("mcpServerStatus/list",target);
    assert.equal(data.length,1);
    const tools = data[0].tools;
    const called = new Set();
    async function call(tool,fields={}) {
      assert(tools[tool],tool);
      called.add(tool);
      const result = await rpc("mcpServer/tool/call",
        {threadId:thread.id,server:"strata",tool,arguments:fields});
      assert(!result.isError,tool+" "+result.content[0].text.slice(0,200));
      const json = JSON.parse(result.content[0].text);
      if (result.structuredContent) assert.deepEqual(result.structuredContent,json);
      if (tool === "render_view" && !fields.pixels) {
        const image = result.content[1];
        assert.equal(image.type,"image");
        assert.equal(image.mimeType,"image/png");
        const png = Buffer.from(image.data,"base64");
        assert.equal(png.readUInt32BE(16),json.width);
        assert.equal(png.readUInt32BE(20),json.height);
      }
      return json;
    }
    assert.equal((await call("inspect_project",{summary:true})).blocks,273);
    assert((await call("describe_step",{op:"replace"})).required.includes("from"));
    assert((await call("lookup_blocks",{query:"oak_stairs"})).material);
    assert.equal((await call("read_region",{part:"Roof profile"})).occupied,7);
    const checks = require("../trials/oak-roof.checks.json");
    const draft = await call("preview_changes",{...plan,...checks,summary:true});
    assert.deepEqual(draft.results,checks.queries.map(()=>({verified:true})));
    assert.equal(draft.report.replaced,54);
    const id = {proposal_id:draft.proposal_id};
    assert.equal((await call("check_build",{...id,summary:true})).checked,273);
    const route = await call("trace_route",{...id,start:[3,1,1],finish:[3,1,7]});
    assert(route.reachable && route.horizontal === 6);
    const {results:[diff,links]} = await call("batch",{...id,queries:[
      {tool:"read_region",changes:true,limit:1},
      {tool:"read_region",part:"Roof profile",copies:true,verify:true}
    ]});
    assert.deepEqual(diff.transitions.map(t=>t.count),[27,27]);
    assert.equal(links.pending_updates,0);
    const image = await call("render_view",{...id,compare:true});
    assert.deepEqual(image.views,[0,2]);
    const pair = await call("render_view",{...id,compare:true,pixels:[[300,116],[825,116]]});
    assert.deepEqual(pair.cells.map(c=>c.state),["spruce_stairs[facing=west]","oak_stairs[facing=west]"]);
    assert.deepEqual(pair.cells[1].link.source_at,[4,7,0]);
    assert.deepEqual(called,new Set(Object.keys(tools)));

    if (live) {
      const server = "strata_editor";
      const {data:editors} = await rpc("mcpServerStatus/list",{threadId:thread.id,serverName:server});
      assert.equal(editors.length,1);
      assert(editors[0].tools.inspect_project && !editors[0].tools.apply_proposal);
      const editorCall = async (tool,fields={}) => rpc("mcpServer/tool/call",
        {threadId:thread.id,server,tool,arguments:fields});
      assert((await editorCall("inspect_project")).isError,"no project is open yet");
      // The registered server looks for open projects here, below the scratch HOME.
      const sharing = path.join(root,".local/share/Strata/Strata/sharing");
      const fixture = spawn(binary,["--fixture"],{
        cwd:work,env:{HOME:root,PATH:process.env.PATH,STRATA_SHARING_DIR:sharing},timeout:20000
      });
      const finished = once(fixture,"close");
      let diagnostics = "";
      fixture.stderr.setEncoding("utf8").on("data",chunk => diagnostics=(diagnostics+chunk).slice(-1000));
      const lines = createInterface({input:fixture.stdout})[Symbol.asyncIterator]();
      assert.equal((await lines.next()).value,"ready","Local test editor unavailable. "+diagnostics);
      const result = await editorCall("inspect_project",{summary:true});
      assert(!result.isError,"connect to the open project");
      const info = JSON.parse(result.content[0].text);
      assert(info.live && !info.output_enabled && info.blocks===274 && info.editor.hotbar.length===9);
      assert(info.snapshot_id && !info.editor.last_review);
      assert((await editorCall("preview_changes",{...plan,snapshot_id:"stale"})).isError);
      const detail = await editorCall("read_region",{points:[[-2,0,0]]});
      assert.equal(JSON.parse(detail.content[0].text).cells[0].state,"stone");
      const answer = await editorCall("preview_changes",{...plan,snapshot_id:info.snapshot_id,queries:[
        {tool:"read_region",part:"Roof profile",copies:true,verify:true},
        {tool:"check_build",summary:true}
      ]});
      const liveDraft = JSON.parse(answer.content[0].text);
      assert.equal(liveDraft.report.replaced,54);
      assert.equal(liveDraft.results[0].pending_updates,0);
      assert.equal(liveDraft.results[1].checked,274);
      const [exit] = await finished;
      assert.equal(exit,0,diagnostics);
      assert((await editorCall("inspect_project")).isError,"editor closure ends sharing");
      console.log("Codex found a temporary editor, saw its unsaved edit and submitted a verified draft.");
    }

    // The desktop registers five independent snapshot tools with a smaller
    // preview signature. Check that the installed server accepts these schemas.
    const dynamicTools = ["read_region","lookup_blocks","trace_route","check_build","preview_changes"]
      .map(name => {
        const {inputSchema,description} = tools[name];
        if (name === "read_region")
          delete inputSchema.properties.details;
        if (name === "preview_changes") {
          inputSchema.properties = {steps:inputSchema.properties.steps};
          inputSchema.required = ["steps"];
          delete inputSchema.properties.steps.items.description;
          const op = inputSchema.properties.steps.items.properties.op;
          op.enum = op.enum.filter(name=>name!=="detail");
        }
        return {name:"strata_"+name,type:"function",description,inputSchema};
      });
    const isolated = await rpc("thread/start",{...config,isolatedDynamicTools:true,dynamicTools,environments:[],
        baseInstructions:"Return JSON only.",developerInstructions:"Strata schema test."});
    assert(isolated.isolatedDynamicTools && isolated.thread.ephemeral);
    assert.equal(isolated.sandbox.type,"readOnly");
    assert.equal(isolated.sandbox.networkAccess,false);
    console.log("Codex called all "+called.size+" compact MCP tools, verified the roof and received a PNG.");
    console.log("Isolated thread accepted "+dynamicTools.length+" tool schemas. No model turn started.");
  } finally {
    proc.stdin.end();
    await done;
  }
}

const root = fs.mkdtempSync(path.join(os.tmpdir(),"strata-codex-client-"));
check(root).finally(() => fs.rmSync(root,{recursive:true,force:true})).catch(error => {
  console.error(error);
  process.exitCode = 1;
});
