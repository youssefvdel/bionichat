#!/usr/bin/env bun
/**
 * End-to-end probe of a running bionichat, through its public tunnel.
 *
 *   bun scripts/probe.ts <base-url>                     handshake + tool list
 *   bun scripts/probe.ts <base-url> system_info         one tool, printed raw
 *   bun scripts/probe.ts <base-url> bash '{"command":"git --version"}'
 *
 * It registers a throwaway OAuth client, completes PKCE S256 against the app's
 * own consent endpoint, then speaks JSON-RPC at /mcp. Nothing is written to
 * disk: the verifier and the token live in memory for one run.
 *
 * This replaces the curl + Python one-offs. They needed a token file and a
 * hand-written `sed` for the code; a tool result also ends with a
 * `[server time …]` stamp, so `json.loads` on the whole text failed — the
 * reason those scripts kept guessing at the payload.
 *
 * Leaves one client record in the app's OAuth store, which the store's own
 * pruning keeps to the newest few.
 */

const base = (process.argv[2] ?? "https://lzite2fohvo7.opentunnel.xyz").replace(/\/$/, "");
const tool = process.argv[3];
const toolArgs: Record<string, unknown> = process.argv[4] ? JSON.parse(process.argv[4]) : {};

const b64url = (value: Uint8Array): string => Buffer.from(value).toString("base64url");

async function form(path: string, fields: Record<string, string>): Promise<Response> {
  return fetch(base + path, {
    method: "POST",
    headers: { "content-type": "application/x-www-form-urlencoded" },
    body: new URLSearchParams(fields),
    redirect: "manual",
  });
}

async function json(path: string, body: unknown): Promise<Record<string, unknown>> {
  const res = await fetch(base + path, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(body),
  });
  const text = await res.text();
  try {
    return JSON.parse(text);
  } catch {
    throw new Error(`${path} returned ${res.status}, not JSON: ${text.slice(0, 300)}`);
  }
}

/** The text of a tool result, whose JSON is followed by a `[server time …]` stamp. */
function resultText(text: string): string {
  return text.slice(0, text.lastIndexOf("}") + 1);
}

const verifier = b64url(crypto.getRandomValues(new Uint8Array(48)));
const challenge = b64url(new Bun.CryptoHasher("sha256").update(verifier).digest());
const redirect = "https://example.com/cb";

const registered = await json("/register", {
  client_name: "probe (scripts/probe.ts)",
  redirect_uris: [redirect],
});
const clientId = String(registered.client_id);

const consent = await form("/authorize", {
  response_type: "code",
  client_id: clientId,
  redirect_uri: redirect,
  code_challenge: challenge,
  code_challenge_method: "S256",
  state: "probe",
  scope_list: "on",
  scope_read: "on",
  scope_write: "on",
  decision: "allow",
});
const location = consent.headers.get("location");
if (!location) {
  throw new Error(`/authorize answered ${consent.status} with no redirect: ${await consent.text()}`);
}
const code = new URL(location).searchParams.get("code");
if (!code) throw new Error(`the redirect carries no code: ${location}`);

const granted = await (await form("/token", {
  grant_type: "authorization_code",
  code,
  redirect_uri: redirect,
  client_id: clientId,
  code_verifier: verifier,
})).json();
const token = String((granted as { access_token?: string }).access_token ?? "");
if (!token) throw new Error("the token endpoint returned no access_token");

async function rpc(method: string, params: unknown): Promise<Record<string, unknown>> {
  const res = await fetch(base + "/mcp", {
    method: "POST",
    headers: { authorization: `Bearer ${token}`, "content-type": "application/json" },
    body: JSON.stringify({ jsonrpc: "2.0", id: 1, method, params }),
  });
  const answer = await res.json();
  if (answer.error) {
    throw new Error(`${method}: ${answer.error.code} ${answer.error.message}`);
  }
  return answer.result;
}

console.log(`probe  ${base}`);
console.log(`client ${clientId}`);

const init = await rpc("initialize", { clientInfo: { name: "probe", version: "1" } });
const instructions = String(init.instructions ?? "");
console.log(`init   ${instructions.length} bytes · ${JSON.stringify(instructions.slice(0, 96))}`);

const listed = await rpc("tools/list", {});
const tools = (listed.tools as { name: string }[]).map((entry) => entry.name);
console.log(`tools  ${tools.join(", ")}`);

if (!tool) process.exit(0);

const call = await rpc("tools/call", { name: tool, arguments: toolArgs });
const blocks = call.content as { type: string; text?: string }[];
for (const block of blocks) {
  if (block.type === "text") console.log(resultText(block.text ?? ""));
}
if (call.isError) process.exitCode = 1;
