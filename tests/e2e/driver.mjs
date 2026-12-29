// A small WebDriver client for the real TekaDrop window (Linux and Windows).
import { execFileSync, spawn } from "node:child_process";
import { writeFileSync } from "node:fs";

const KEY = "element-6066-11e4-a52e-4f735466cecf";
export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/**
 * `inside` runs the app and its driver behind a command such as
 * ["ip", "netns", "exec", "b"], which gives it a network of its own.
 */
export async function start(application, env = {}, { port = 4444, inside = [] } = {}) {
  const base = `http://127.0.0.1:${port}`;
  async function call(method, path, body) {
    let reply;
    if (inside.length) {
      const args = ["-s", "-X", method, "-H", "content-type: application/json", ...(body ? ["-d", "@-"] : []), base + path];
      const out = execFileSync(inside[0], [...inside.slice(1), "curl", ...args], { encoding: "utf8", input: body && JSON.stringify(body), maxBuffer: 1e8 });
      reply = JSON.parse(out);
    } else {
      const res = await fetch(base + path, { method, body: body && JSON.stringify(body), headers: { "content-type": "application/json" } });
      reply = await res.json();
    }
    if (reply.value?.error) throw new Error(`${reply.value.error}: ${reply.value.message}`);
    return reply.value;
  }
  const command = [...inside, "tauri-driver", "--port", String(port), "--native-port", String(port + 1)];
  const driver = spawn(command[0], command.slice(1), { stdio: "ignore", env: { ...process.env, ...env } });
  for (let i = 0; ; i++) {
    try { await call("GET", "/status"); break; } catch (e) { if (i > 50) throw e; await sleep(100); }
  }
  const session = await call("POST", "/session", { capabilities: { alwaysMatch: { "tauri:options": { application } } } });
  const at = (p) => `/session/${session.sessionId}${p}`;
  const run = (script, ...args) => call("POST", at("/execute/sync"), { script, args });

  const app = {
    run,
    async stop() { await call("DELETE", at("")).catch(() => {}); driver.kill(); await sleep(400); },
    async find(xpath, ms = 5000) {
      for (const end = Date.now() + ms; ; await sleep(50)) {
        const found = await call("POST", at("/elements"), { using: "xpath", value: xpath });
        if (found.length) return found[0][KEY];
        if (Date.now() > end) throw new Error(`not found: ${xpath}`);
      }
    },
    async gone(xpath, ms = 5000) {
      for (const end = Date.now() + ms; ; await sleep(50)) {
        if (!(await call("POST", at("/elements"), { using: "xpath", value: xpath })).length) return;
        if (Date.now() > end) throw new Error(`still there: ${xpath}`);
      }
    },
    async click(xpath) { await call("POST", at(`/element/${await app.find(xpath)}/click`), {}); },
    /** A button by its exact label or text. */
    button: (label) => app.click(`//button[normalize-space(.)="${label}" or @aria-label="${label}"]`),
    text: (text) => app.find(`//*[contains(normalize-space(text()),"${text}")]`),
    async type(xpath, text) { await call("POST", at(`/element/${await app.find(xpath)}/value`), { text }); },
    async clear(xpath) { await call("POST", at(`/element/${await app.find(xpath)}/clear`), {}); },
    async keys(...keys) {
      const actions = [...keys.map((value) => ({ type: "keyDown", value })), ...keys.reverse().map((value) => ({ type: "keyUp", value }))];
      await call("POST", at("/actions"), { actions: [{ type: "key", id: "k", actions }] });
    },
    async size(width, height) { await call("POST", at("/window/rect"), { width, height }); await sleep(300); },
    async shot(file) { await sleep(250); writeFileSync(file, Buffer.from(await call("GET", at("/screenshot")), "base64")); },
  };
  return app;
}
export const sh = (cmd, args, options = {}) => execFileSync(cmd, args, { encoding: "utf8", ...options });
