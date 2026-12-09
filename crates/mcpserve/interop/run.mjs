// mcpserve interoperability check with the official MCP TypeScript SDK clients.
//
//   node run.mjs <path to the demo server binary>
//
// - @modelcontextprotocol/sdk 1.32.2 Client: the 2025-11-25 initialize handshake.
// - @modelcontextprotocol/client 2.5.0 Client: 2026-07-28 pinned (server/discover,
//   stateless per-request _meta), 'auto' negotiation, and its default legacy mode.
// Each client lists tools, calls them (structured output is validated by the SDK
// against outputSchema), sends bad arguments, hits a panicking tool, and checks the
// server is still serving afterwards. Exit status 0 = all checks passed.
import assert from "node:assert/strict";
import { Client as ClientV1 } from "@modelcontextprotocol/sdk/client/index.js";
import { StdioClientTransport as StdioV1 } from "@modelcontextprotocol/sdk/client/stdio.js";
import { Client as ClientV2 } from "@modelcontextprotocol/client";
import { StdioClientTransport as StdioV2 } from "@modelcontextprotocol/client/stdio";

const server = process.argv[2];
if (!server) {
  console.error("usage: node run.mjs <demo server binary>");
  process.exit(2);
}

let passed = 0;
function ok(label) {
  passed += 1;
  console.log(`  ok  ${label}`);
}

async function rejectsWith(promise, code, label) {
  try {
    await promise;
  } catch (e) {
    assert.equal(e.code, code, `${label}: ${e}`);
    ok(`${label} -> JSON-RPC ${code}`);
    return;
  }
  assert.fail(`${label}: expected JSON-RPC error ${code}`);
}

async function exercise(client, label) {
  const { tools } = await client.listTools();
  assert.deepEqual(tools.map((t) => t.name), ["add", "echo", "delete_note", "boom", "bad_output"]);
  const add = tools[0];
  assert.equal(add.title, "Add two integers");
  assert.deepEqual(add.annotations, {
    title: "Add two integers", readOnlyHint: true, destructiveHint: false, idempotentHint: true, openWorldHint: false,
  });
  assert.equal(add.outputSchema.type, "object");
  ok(`${label}: tools/list (5 tools, annotations, outputSchema)`);

  const sum = await client.callTool({ name: "add", arguments: { a: 2, b: 3 } });
  assert.equal(sum.isError, false);
  assert.deepEqual(sum.structuredContent, { sum: 5 });
  assert.equal(sum.content[0].text, "2 + 3 = 5");
  assert.equal(JSON.parse(sum.content[1].text).sum, 5);
  ok(`${label}: tools/call add -> structuredContent validated by the SDK`);

  const echo = await client.callTool({ name: "echo", arguments: { text: "hi", times: 2 } });
  assert.equal(echo.content[0].text, "hi hi");
  ok(`${label}: tools/call echo (text only)`);

  const bad = await client.callTool({ name: "add", arguments: { a: 2, b: "3" } });
  assert.equal(bad.isError, true);
  assert.equal(bad.content[0].text, 'Invalid arguments for tool add: $.b: expected integer, got string "3"');
  ok(`${label}: bad arguments -> isError with the failing field`);

  const handlerError = await client.callTool({ name: "delete_note", arguments: { id: "n1" } });
  assert.equal(handlerError.isError, true);
  ok(`${label}: handler error result`);

  await rejectsWith(client.callTool({ name: "boom", arguments: {} }), -32603, `${label}: panicking tool`);
  await rejectsWith(client.callTool({ name: "nope", arguments: {} }), -32602, `${label}: unknown tool`);
  const after = await client.callTool({ name: "add", arguments: { a: 40, b: 2 } });
  assert.deepEqual(after.structuredContent, { sum: 42 });
  ok(`${label}: still serving after the panic`);
}

async function v1() {
  const client = new ClientV1({ name: "interop-v1", version: "1.0.0" });
  await client.connect(new StdioV1({ command: server, args: [], stderr: "ignore" }));
  const info = client.getServerVersion();
  assert.equal(info.name, "mcpserve-demo");
  assert.equal(info.title, "mcpserve demo");
  assert.match(client.getInstructions(), /Call add instead/);
  ok("sdk 1.32.2: initialize (2025-11-25), serverInfo, instructions");
  await client.ping();
  ok("sdk 1.32.2: ping");
  await exercise(client, "sdk 1.32.2");
  await client.close();
}

async function v2(mode, expectEra, expectVersion) {
  const options = mode === undefined ? {} : { versionNegotiation: { mode } };
  const client = new ClientV2({ name: "interop-v2", version: "2.0.0" }, options);
  await client.connect(new StdioV2({ command: server, args: [], stderr: "ignore" }));
  const label = `client 2.5.0 ${JSON.stringify(mode ?? "default")}`;
  assert.equal(client.getProtocolEra(), expectEra, `${label}: era`);
  assert.equal(client.getNegotiatedProtocolVersion(), expectVersion, `${label}: version`);
  assert.equal(client.getServerVersion()?.name, "mcpserve-demo");
  if (expectEra === "modern") {
    const discover = client.getDiscoverResult();
    assert.ok(discover.supportedVersions.includes("2026-07-28"));
    assert.equal(discover.cacheScope, "public");
    assert.ok(discover.ttlMs > 0);
    assert.match(discover.instructions, /Call add instead/);
  }
  ok(`${label}: connected, era ${expectEra}, version ${expectVersion}`);
  await exercise(client, label);
  await client.close();
}

try {
  await v1();
  await v2({ pin: "2026-07-28" }, "modern", "2026-07-28");
  await v2("auto", "modern", "2026-07-28");
  await v2(undefined, "legacy", "2025-11-25");
  console.log(`interop: ${passed} checks passed (sdk 1.32.2, client 2.5.0 x3 modes)`);
  process.exit(0);
} catch (e) {
  console.error(`interop: FAILED after ${passed} checks: ${e?.stack ?? e}`);
  process.exit(1);
}
