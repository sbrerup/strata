#!/usr/bin/env node
"use strict";

// Simulated Codex protocol for headless tests. Only request method names are logged.
const assert = require("node:assert/strict");
const {appendFileSync} = require("node:fs");
const {createInterface} = require("node:readline");
const {STRATA_TEST_SCENARIO: scenario = "normal", STRATA_TEST_LOG: log} = process.env;
for (const name of ["OPENAI_API_KEY", "CODEX_API_KEY", "STRATA_AI_KEY"])
  assert(!Object.hasOwn(process.env, name), name + " leaked to Codex");

if (scenario === "read-only") {
  process.stderr.write("Error: failed to initialize sqlite state runtime under /private/profile: " +
    "Read-only file system (os error 30)\n");
  process.exitCode = 1;
  return;
}

const tools = scenario.startsWith("tools-");
const send = message => process.stdout.write(JSON.stringify(message) + "\n");
const notify = (method, params) => send({method, params});
let signedIn = !["browser", "signed-out"].includes(scenario);
let expected = "initialize";
let routingPending = ["delayed-workspace", "switched-late"].includes(scenario);

function answer({threadId, input, ...options}) {
  assert.equal(threadId, "t");
  assert(!Object.keys(options).some(key => /tool|command|auth|token|key/i.test(key)));
  assert(input.every(entry => ["text", "image"].includes(entry.type)));
  const texts = input.filter(entry => entry.type === "text");
  assert.equal(texts.length, 1);
  assert(!/api[_-]?key|authorization|bearer |access_token|refresh_token|@example\.invalid/i.test(texts[0].text));
  const {prompt, context, previous} = JSON.parse(texts[0].text);
  assert(typeof prompt === "string" && prompt.trim());
  assert(context.parts.some(part => part.name === "Roof profile"));
  assert.deepEqual(context.selectionMap.layers, [["A.....B"],[".A...B."],["..A.B.."],["...C..."]]);
  const refining = previous && Object.keys(previous).length > 0;
  if (refining) {
    assert(context.previousReport && previous.steps[0].to === "oak_stairs");
    const images = input.filter(entry => entry.type === "image");
    assert.equal(images.length, 1);
    const prefix = "data:image/png;base64,";
    assert(images[0].url.startsWith(prefix));
    const png = Buffer.from(images[0].url.slice(prefix.length), "base64");
    assert.equal(png.subarray(0, 8).toString("hex"), "89504e470d0a1a0a");
    assert.deepEqual([png.readUInt32BE(16), png.readUInt32BE(20)], [1024, 390]);
  }
  const step = {op: scenario === "bad-plan" ? "unknown" : "replace",
    from: "spruce_stairs", to: refining ? "birch_stairs" : "oak_stairs", linked: true};
  return JSON.stringify({plans: [{title: refining ? "Pale birch" : "Warm oak", steps: [step]}]});
}

let call = 0, tested;
function tool(name, args, extra = {}) {
  const callId = "test-" + ++call;
  send({method:"item/tool/call", id:callId, params:{
    threadId:"t", turnId:"u", callId, tool:"strata_" + name, arguments:args, ...extra
  }});
}
const roof = to => ({op:"replace", from:"spruce_stairs", to, linked:true});
function toolResult({id, result}) {
  assert.equal(id, "test-" + call);
  assert.equal(result.contentItems.length, 1);
  const item = result.contentItems[0];
  assert.equal(item.type, "inputText");
  assert(!/fake-key|@example.invalid|png_base64|output_enabled/.test(item.text));
  if (scenario === "tools-budget")
    return tool("lookup_blocks", {query:"stone"});
  if (scenario === "tools-duplicate")
    return tool("lookup_blocks", {query:"stone"}, {callId:id});
  assert.equal(scenario, "tools-repair");
  assert.equal(result.success, ![2,3,8].includes(call));
  const data = result.success ? JSON.parse(item.text) : item.text;
  switch (call) {
    case 1:
      assert(data.palette.some(s => s.includes("spruce_stairs")));
      return tool("preview_changes", {steps:[roof("oak_planks")]});
    case 2:
      assert.match(data,/Step 1.*matching shapes/);
      return tool("preview_changes", {steps:[roof("oak_stairs")],views:[0]});
    case 3:
      assert.match(data,/only the complete steps/);
      return tool("lookup_blocks", {query:"oak_stairs"});
    case 4:
      assert(data.material && data.states.facing.includes("west"));
      return tool("preview_changes", {steps:[roof("oak_stairs")]});
    case 5:
      assert.equal(data.report.replaced,54);
      assert.equal(data.report.issues,0);
      assert(!data.plan);
      tested = data.proposal_id;
      return tool("read_region", {part:"Roof profile",proposal_id:tested});
    case 6:
      assert(data.palette.some(s => s.includes("oak_stairs")));
      return tool("check_build", {proposal_id:tested});
    case 7:
      assert.equal(data.materials["minecraft:oak_stairs"],54);
      return tool("read_region", {details:true});
    case 8: {
      assert.match(data,/Furnishing details are unavailable/);
      if (log) appendFileSync(log,"repair-verified\n");
      const text = JSON.stringify({plans:[{title:"Verified stairs",proposal_id:tested}]});
      const final = {type:"agentMessage",id:"m",phase:"final_answer",text};
      return notify("turn/completed",{threadId:"t",turn:{id:"u",status:"completed",items:[final]}});
    }
    default: assert.fail("unexpected planning call");
  }
}

createInterface({input: process.stdin}).on("line", line => {
  const message = JSON.parse(line);
  if (message.result) return toolResult(message);
  const {method, id, params: p = {}} = message;
  const reply = result => send({id, result});
  if (log) appendFileSync(log, method + "\n");
  if (method !== "turn/start") assert(!line.includes("Roof profile") && !line.includes("data:image/"));
  if (method === "turn/interrupt" || method === "account/login/cancel") return reply({});
  assert.equal(method, expected);
  switch (method) {
    case "initialize":
      assert.equal(p.capabilities.experimentalApi, true);
      expected = "initialized";
      return reply({userAgent: "strata-fixture"});
    case "initialized":
      assert.equal(id, undefined);
      expected = "config/read";
      return;
    case "config/read":
      expected = "account/read";
      return reply({config: {model_provider: "openai", chatgpt_base_url: "https://chatgpt.com/backend-api/",
        openai_base_url: scenario === "custom" ? "https://custom.invalid/v1" : null}});
    case "account/read": {
      expected = signedIn ? "thread/start" : "account/login/start";
      const switched = scenario === "switched";
      const account = !signedIn ? null : scenario === "api" ? {type: "apiKey"} : {
        type: "chatgpt", email: scenario === "no-email" ? null :
          switched ? "other@example.invalid" : "builder@example.invalid",
        planType: "plus", workspaceName: scenario === "personal" ? null : "Lab"
      };
      if (routingPending) {
        routingPending = false;
        expected = "account/read";
        reply({requiresOpenaiAuth: true, account, workspaceRouting: null, userId: "user-id"});
        return notify("account/updated", {authMode: "chatgpt", planType: "plus", reason: "workspaceRoutingReady"});
      }
      const newWorkspace = ["switched-workspace", "switched-late"].includes(scenario);
      const workspaceRouting = {chatgptAccountId: newWorkspace ? "other-lab" : "lab"};
      return reply({requiresOpenaiAuth: true, account, workspaceRouting,
        userId: !account ? null : switched ? "other-id" : "user-id"});
    }
    case "account/login/start": {
      assert.equal(p.type, "chatgpt");
      if (scenario === "signed-out")
        return send({id, error: {code: -32000, message: "Sign-in unavailable in fixture"}});
      signedIn = true;
      expected = "account/read";
      const loginId = "fixture-login";
      reply({type: "chatgpt", loginId, authUrl: "https://auth.openai.com/authorize?state=fake"});
      return notify("account/login/completed", {loginId, success: true, error: null});
    }
    case "thread/start":
      assert.equal(p.isolatedDynamicTools, true);
      if (tools) {
        assert.deepEqual(p.dynamicTools.map(t => t.name).sort(), ["strata_check_build","strata_lookup_blocks",
          "strata_preview_changes","strata_read_region","strata_trace_route"]);
        assert(p.dynamicTools.every(t => t.type === "function" && t.inputSchema.type === "object"));
        assert(!JSON.stringify(p.dynamicTools).includes("describe_step"));
        assert(!JSON.stringify(p.dynamicTools).includes('"details"'));
        assert(!JSON.stringify(p.dynamicTools).includes('"detail"'));
        assert(p.developerInstructions.includes("strata_preview_changes"));
      } else assert.deepEqual(p.dynamicTools ?? [], []);
      assert.deepEqual(p.environments, []);
      assert(p.baseInstructions && p.developerInstructions);
      assert.equal(p.ephemeral, true);
      assert.equal(p.approvalPolicy, "never");
      assert.equal(p.sandbox, "read-only");
      assert.equal(p.modelProvider, "openai");
      expected = "turn/start";
      return reply({thread: {id: "t", ephemeral: true}, modelProvider: "openai",
        isolatedDynamicTools: scenario !== "no-isolation", sandbox: {type: "readOnly", networkAccess: false},
        approvalPolicy: "never"});
    case "turn/start": {
      const text = answer(p);
      expected = null;
      if (scenario === "hang") return;
      const final = {type: "agentMessage", id: "m", phase: "final_answer", text};
      if (scenario === "already-complete")
        return reply({turn: {id: "u", status: "completed", items: [final]}});
      reply({turn: {id: "u", status: "inProgress"}});
      if (scenario === "tools-repair" || scenario === "unrequested")
        return tool("read_region",{part:"Roof profile"});
      if (scenario === "tools-budget" || scenario === "tools-duplicate")
        return tool("lookup_blocks",{query:"stone"},{namespace:null});
      if (scenario === "tools-mismatch") return tool("read_region",{}, {turnId:"wrong"});
      if (scenario === "tools-namespace") return tool("read_region",{}, {namespace:5});
      if (scenario === "tools-write") return tool("apply_proposal",{approve:true,proposal_id:"fake"});
      if (scenario === "tools-fake") {
        final.text = JSON.stringify({plans:[{proposal_id:"unknown"}]});
        return notify("turn/completed",{threadId:"t",turn:{id:"u",status:"completed",items:[final]}});
      }
      if (scenario === "oversized") {
        const large = {...final, text: "x".repeat(256 * 1024 + 1)};
        return notify("turn/completed", {threadId: "t", turn: {id: "u", status: "completed", items: [large]}});
      }
      if (scenario === "model-error" || scenario === "unauthorized") {
        const codexErrorInfo = scenario === "model-error" ? "modelNotFound" :
          {httpConnectionFailed: {httpStatusCode: 401}};
        return notify("turn/completed", {threadId: "t", turn: {id: "u", status: "failed",
          items: [final], error: {codexErrorInfo, message: "private details"}}});
      }
      if (scenario === "turn-items" || scenario === "partial-only") {
        const partial = {...final, id: "p", phase: "partial_answer"};
        const items = scenario === "turn-items" ? [partial, final, {type: "reasoning"}] : [partial];
        return notify("turn/completed", {threadId: "t", turn: {id: "u", status: "completed", items}});
      }
      notify("item/completed", {threadId: "t", turnId: "u", item: final});
      return notify("turn/completed", {threadId: "t", turn: {id: "u", status: "completed"}});
    }
    default: assert.fail("Unexpected method");
  }
});
