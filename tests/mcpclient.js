"use strict";

const assert = require("node:assert/strict");
const {spawn} = require("node:child_process");
const os = require("node:os");
const path = require("node:path");
const {performance} = require("node:perf_hooks");
const {once} = require("node:events");
const {createInterface} = require("node:readline");

// The program to test: the release build, or the one that a suite is given.
function program(file) {
  const full = path.resolve(file || path.join(__dirname, "../target/release/strata"));
  return process.platform === "win32" && !path.extname(full) ? full + ".exe" : full;
}
const binary = program(process.argv[2]);
// Agents can run where there is no display.
const env = {...process.env, DISPLAY: "", WAYLAND_DISPLAY: "",
  // Never join a project the builder has open.
  STRATA_SHARING_DIR: path.join(os.tmpdir(), "strata-no-sessions")};
const modern = {
  "io.modelcontextprotocol/protocolVersion": "2026-07-28",
  "io.modelcontextprotocol/clientCapabilities": {},
  "io.modelcontextprotocol/clientInfo": {name: "strata-test", version: "1"}
};

async function session(args, run, metadata, {strata = binary, observe, wire, preflight = true} = {}) {
  const child = spawn(strata, ["--mcp", ...args], {env, timeout: 25000});
  const done = once(child, "close");
  const lines = createInterface({input: child.stdout})[Symbol.asyncIterator]();
  let errors = "", counter = 0;
  const write = line => {
    wire?.("request",Buffer.byteLength(line)+1);
    child.stdin.write(line+"\n");
  };
  child.stderr.setEncoding("utf8").on("data", chunk => errors += chunk);
  async function send(line) {
    const start = performance.now();
    write(line);
    const result = await lines.next();
    const elapsed = performance.now() - start;
    assert(!result.done, "Strata closed unexpectedly. " + errors);
    wire?.("reply",Buffer.byteLength(result.value)+1);
    const response = JSON.parse(result.value);
    if (observe) observe({elapsed, request: Buffer.byteLength(line), reply: Buffer.byteLength(result.value),
                          text: Buffer.byteLength(response.result?.content?.[0]?.text || "")});
    assert.equal(response.jsonrpc, "2.0");
    return response;
  }
  async function rpc(method, params = {}, error) {
    const id = ++counter % 2 ? counter : "request-" + counter;
    const message = {jsonrpc: "2.0", id, method, params: {_meta: metadata, ...params}};
    const reply = await send(JSON.stringify(message));
    assert.equal(reply.id, id, "unexpected response or notification");
    assert.equal(reply.error?.code, error, method + " " + JSON.stringify(reply.error));
    if (error) return reply.error;
    if (metadata) assert.equal(reply.result.resultType, "complete");
    return reply.result;
  }
  async function tool(name, args = {}, refused = false) {
    const result = await rpc("tools/call", {name, arguments: args});
    const text = result.content[0].text;
    assert.equal(result.isError, refused, name + " " + text.slice(0, 400));
    if (refused) return text;
    assert.deepEqual(result.structuredContent, JSON.parse(text), name);
    if (name === "render_view" && args.pixels) {
      assert.equal(result.content.length,1);
      assert.deepEqual(result.structuredContent.cells.map(c=>c.pixel),args.pixels);
    } else if (name === "render_view" || result.content[1]) {
      const png = result.content[1];
      assert.equal(png.type, "image");
      assert.equal(png.mimeType, "image/png");
      const bytes = Buffer.from(png.data, "base64");
      assert.equal(bytes.subarray(0, 8).toString("hex"), "89504e470d0a1a0a");
      const view = result.structuredContent.view || result.structuredContent;
      assert.equal(bytes.readUInt32BE(16), view.width);
      assert.equal(bytes.readUInt32BE(20), view.height);
      return {...result.structuredContent, bytes};
    }
    return result.structuredContent;
  }
  try {
    if (metadata) {
      const bad = {...metadata, "io.modelcontextprotocol/protocolVersion": "unsupported"};
      const error = await rpc("server/discover", {_meta: bad}, -32022);
      assert(error.data.supported.includes("2026-07-28"));
      assert((await rpc("server/discover")).supportedVersions.includes("2026-07-28"));
    } else {
      if (preflight) await rpc("tools/list", {}, -32600);
      const init = await rpc("initialize", {
        protocolVersion: "2025-11-25", capabilities: {}, clientInfo: {name: "strata-test", version: "1"}
      });
      assert.equal(init.protocolVersion, "2025-11-25");
      assert.deepEqual(init.capabilities.tools, {});
      write('{"jsonrpc":"2.0","method":"notifications/initialized"}');
    }
    if (preflight) await rpc("ping");
    await run({rpc, send, tool});
  } finally {
    child.stdin.end();
    const [code, signal] = await done;
    assert.equal(code, 0, "Strata MCP stopped " + (signal || "") + " " + errors);
  }
}

module.exports = {binary, env, modern, program, session};
