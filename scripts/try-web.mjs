// Opens a page made by build-web.mjs in a browser without a window, and waits for MCS's first picture:
//
//   node scripts/try-web.mjs <folder> <picture.png> [--browser <program>] [--port 8080]
//
// The page can reach nothing but this PC, so its map stays empty. Fails when MCS doesn't start.
import { spawn } from "node:child_process";
import fs from "node:fs";
import http from "node:http";
import os from "node:os";
import path from "node:path";

const args = process.argv.slice(2);
const option = (name, or) => (args.includes(name) ? args.splice(args.indexOf(name), 2)[1] : or);
const browser = option("--browser", "google-chrome");
const port = Number(option("--port", "8080"));
const [folder, picture] = args;
const WAIT_MS = 120_000;

const TYPES = { ".html": "text/html", ".js": "text/javascript", ".wasm": "application/wasm", ".png": "image/png" };
const server = http.createServer((ask, answer) => {
  const file = path.join(folder, path.normalize(new URL(ask.url, "http://x").pathname).replace(/[\\/]$/, "/index.html"));
  if (!fs.existsSync(file)) return answer.writeHead(404).end();
  answer.writeHead(200, { "Content-Type": TYPES[path.extname(file)] ?? "application/octet-stream" });
  fs.createReadStream(file).pipe(answer);
});
await new Promise((ready) => server.listen(port, "127.0.0.1", ready));

const profile = fs.mkdtempSync(path.join(os.tmpdir(), "mcs-try-web-"));
const flags = ["--headless=new", `--user-data-dir=${profile}`, `--remote-debugging-port=${port + 1}`, "--window-size=1400,850", "--no-first-run"];
// A CI runner has no GPU and allows no sandbox.
if (process.env.CI) flags.push("--no-sandbox", "--enable-unsafe-swiftshader");
const chrome = spawn(browser, [...flags, "--host-resolver-rules=MAP * ~NOTFOUND , EXCLUDE 127.0.0.1", "about:blank"], { stdio: "ignore" });
const gone = new Promise((done) => chrome.on("exit", done).on("error", done));

const until = Date.now() + WAIT_MS;
async function eventually(look, what) {
  while (Date.now() < until) {
    const found = await look().catch(() => undefined);
    if (found) return found;
    await new Promise((r) => setTimeout(r, 200));
  }
  throw new Error(`no ${what} in ${WAIT_MS / 1000} s`);
}

let failed;
let send;
try {
  const page = await eventually(async () => (await (await fetch(`http://127.0.0.1:${port + 1}/json/list`)).json()).find((t) => t.type === "page"), "browser");
  const socket = new WebSocket(page.webSocketDebuggerUrl);
  await new Promise((open, no) => Object.assign(socket, { onopen: open, onerror: no }));
  const waiting = new Map();
  let id = 0;
  socket.onmessage = ({ data }) => {
    const m = JSON.parse(data);
    if (m.id) waiting.get(m.id)?.(m.result);
    if (m.method === "Runtime.consoleAPICalled") console.log(...m.params.args.map((a) => a.value ?? a.description));
  };
  send = (method, params = {}) => new Promise((r) => waiting.set(++id, r) && socket.send(JSON.stringify({ id, method, params })));
  const inPage = async (expression) => (await send("Runtime.evaluate", { expression, returnByValue: true })).result.value;
  await send("Runtime.enable");
  const began = Date.now();
  await send("Page.navigate", { url: `http://127.0.0.1:${port}/` });
  // MCS takes the page's note away with its first picture, or says in it why there is none.
  const note = 'document.getElementById("note")';
  const state = await eventually(() => inPage(`document.getElementById("mcs") && (${note} ? !${note}.querySelector("progress") && ${note}.textContent : "started")`), "picture");
  console.log(`${path.basename(folder)}: ${state} after ${Date.now() - began} ms`);
  if (state !== "started") throw new Error(state);
  // The panels that come after the first picture.
  await new Promise((r) => setTimeout(r, 5000));
  if (await inPage(`!!${note}`)) throw new Error(await inPage(`${note}.textContent`));
} catch (e) {
  failed = e;
}
if (send) {
  const shot = await send("Page.captureScreenshot");
  fs.writeFileSync(picture, Buffer.from(shot.data, "base64"));
  void send("Browser.close");
}
await Promise.race([gone, new Promise((r) => setTimeout(r, 5000))]);
chrome.kill();
server.close();
server.closeAllConnections();
fs.rmSync(profile, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
if (failed) {
  console.error(`try-web: ${failed.message}`);
  process.exit(1);
}
process.exit(0);
