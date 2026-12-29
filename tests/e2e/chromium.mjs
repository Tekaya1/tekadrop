// Opens every page in Chromium, the engine WebView2 uses on Windows. The
// Linux window uses WebKit, which hides Chromium-only faults.
// The engine is replaced by empty answers: this checks the interface only.
//   npm run build && npm run e2e:chromium      (needs Playwright's Chromium)
import assert from "node:assert/strict";
import { chromium } from "playwright";
import { preview } from "vite";

const server = await preview({ preview: { port: 4179, strictPort: true } });
const browser = await chromium.launch();
const page = await browser.newPage({ viewport: { width: 1120, height: 740 } });
const errors = [];
page.on("pageerror", (e) => errors.push(e.message));
page.on("console", (m) => m.type() === "error" && errors.push(m.text()));

await page.addInitScript(() => {
  const now = Date.now();
  const settings = { deviceId: "test", deviceName: "Test PC", deviceColor: "apricot", theme: "dark", language: "en", downloadDir: null, clipboardKeep: 100, welcomed: true, discoverable: true, notifications: true, clipboardSync: true, clipboardRecord: false, background: true, backgroundTold: true };
  const device = (id, name, online) => ({ id, name, os: "Windows 11", color: "mint", allowFiles: true, autoAccept: false, allowClipboard: name !== "Phone", allowInbox: true, clipboardRefused: name === "Old PC", outdated: name === "Laptop", paused: false, pairedAt: now, lastSeenAt: now, online, address: online ? "192.168.1.9" : null, latency: online ? 2 : null, forgotUs: false });
  window.fire = (name) => handlers.get(name)?.forEach((h) => h({ event: name, payload: null }));
  const handlers = new Map(); const callbacks = [];
  const item = (id, kind, body, tags = []) => ({ id, kind, body, tags, favorite: false, sourceDevice: kind === "file" ? "d1" : null, transferId: kind === "file" ? "1" : null, deliveries: kind === "note" ? [{ deviceId: "d1", state: "waiting" }, { deviceId: "d2", state: "delivered" }, { deviceId: "d3", state: "refused" }] : [], createdAt: now, updatedAt: now });
  const answers = {
    app_info: () => ({ version: "test", settings, system: { os: "Windows 11 Pro", hostName: "PC", addresses: ["192.168.1.2"] }, downloadDir: "C:\\Downloads" }),
    settings_update: ({ patch }) => Object.assign(settings, patch),
    storage: () => ({ disk: { freeBytes: 5e10, totalBytes: 1e11 }, databaseBytes: 90000 }),
    autostart_get: () => false,
    inbox_list: () => [item("1", "note", "note #a", ["a"]), item("2", "link", "https://example.com/x"), item("3", "snippet", "a\n  b"), item("4", "file", "photo.jpg (+2)")],
    inbox_tags: () => [{ tag: "a", count: 1 }],
    clipboard_list: () => [{ id: "1", body: "text", pinned: false, sourceDevice: "gone", createdAt: now }],
    outbox_list: () => [{ id: "1", name: "a.pdf", isFolder: false, files: 1, bytes: 10, skipped: 0, state: "ready" }],
    transfers_list: () => [{ id: "1", direction: "received", sourceName: "Laptop", destinationName: "Test PC", itemName: "a.zip", rootCount: 3, fileCount: 9, totalBytes: 5e6, status: "failed", verification: "mismatch", startedAt: now, finishedAt: now, error: "mismatch" }],
    devices_list: () => [device("d1", "Laptop", true), device("d2", "Old PC", false), { ...device("d3", "Phone", false), forgotUs: true }, { ...device("d4", "Desk", false), paused: true }],
    nearby_list: () => [{ id: "n1", name: "Tablet", os: "Android", color: "rose" }],
    network_status: () => ({ running: true, discovery: true, port: 47823 }),
    pairing_get: () => window.pairing ?? null, pairing_open: () => { window.pairing = { link: { text: "tekadrop://", qr: Array.from({ length: 441 }, (_, i) => i % 2 === 0), secondsLeft: 100 }, peer: null, step: null }; setTimeout(() => window.fire("pairing-changed")); },
    pairing_close: () => null, pair_nearby: () => null, inbox_send: () => null, pairing_decide: () => null,
    transfer_live: () => window.live ?? [], transfer_answer: () => null, device_update: () => null,
    transfer_totals: () => ({ sentBytes: 0, receivedBytes: 0, completed: 0 }),
    "plugin:event|listen": ({ event, handler }) => { handlers.set(event, [...(handlers.get(event) ?? []), callbacks[handler]]); return 1; }, "plugin:event|unlisten": () => null,
  };
  window.__TAURI_INTERNALS__ = {
    transformCallback: (f) => callbacks.push(f) - 1,
    invoke: async (cmd, args) => { if (!answers[cmd]) throw new Error(`no answer for ${cmd}`); return structuredClone(answers[cmd](args)); },
  };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} };
});

try {
  console.log("Chromium", browser.version());
  await page.goto("http://localhost:4179");
  await page.getByRole("heading", { level: 1, name: /Good/ }).waitFor();
  console.log("scrollTo returns", await page.evaluate(() => String(document.body.scrollTo(0, 0))));
  const pages = ["Transfer", "Clipboard", "Personal inbox", "Devices", "History", "Settings", "Overview"];
  for (const name of [...pages, ...pages]) {
    await page.getByRole("button", { name, exact: true }).first().click();
    if (name === "Overview") await page.getByRole("heading", { level: 1, name: /Good/ }).waitFor({ timeout: 3000 });
    else await page.getByRole("heading", { level: 1, name }).waitFor({ timeout: 3000 });
    if (process.env.SHOTS) await page.screenshot({ path: `${process.env.SHOTS}/chromium-${name.replace(" ", "-")}.png` });
    console.log("ok  ", name);
  }
  await page.keyboard.press("Control+k");
  await page.getByPlaceholder("Go to a page").fill("dev");
  await page.keyboard.press("Enter");
  await page.getByRole("heading", { level: 1, name: "Devices" }).waitFor({ timeout: 3000 });
  await page.getByRole("button", { name: "Settings", exact: true }).click();
  await page.getByRole("button", { name: "Français" }).click();
  await page.getByRole("button", { name: "Clair", exact: true }).click();
  await page.getByRole("combobox").click();
  await page.keyboard.press("Escape");
  await page.getByRole("button", { name: "Boîte personnelle", exact: true }).click();
  await page.getByRole("button", { name: "Modifier" }).first().click();
  await page.getByRole("dialog").waitFor({ timeout: 3000 });
  await page.keyboard.press("Escape");
  await page.getByRole("button", { name: "Exporter", exact: true }).click();
  await page.getByRole("menuitem").first().waitFor({ timeout: 3000 });
  assert.deepEqual(errors, []);
  await page.keyboard.press("Escape");

  await page.getByRole("button", { name: "Boîte personnelle", exact: true }).click();
  await page.getByRole("button", { name: "Envoyer à un appareil" }).first().click();
  await page.getByRole("menuitem", { name: "Tous les appareils" }).click();
  await page.getByRole("button", { name: "Presse-papiers", exact: true }).click();
  await page.getByText("ne l’accepte pas encore").waitFor({ timeout: 3000 });
  if (process.env.SHOTS) await page.screenshot({ path: `${process.env.SHOTS}/chromium-share.png` });

  // Every step of pairing, every state of a transfer.
  await page.getByRole("button", { name: "Appareils", exact: true }).click();
  await page.getByRole("button", { name: "Associer un appareil" }).first().click();
  await page.getByRole("dialog").getByText("Tablet").waitFor({ timeout: 3000 });
  const peer = { name: "Tablet", os: "Android", color: "rose" };
  for (const [step, text] of [
    [{ step: "connecting" }, "Connexion à Tablet"], [{ step: "confirm", digits: "012345" }, "Oui, même numéro"],
    [{ step: "waiting", digits: "012345" }, "Confirmez maintenant"], [{ step: "confirm", digits: null }, "Associer Tablet"],
    [{ step: "failed", error: "pairBadLink" }, "Ce lien n’est plus valable"], [{ step: "done" }, "Tablet est associé"],
  ]) {
    await page.evaluate(([step, peer]) => { window.pairing = { link: null, peer, step }; window.fire("pairing-changed"); }, [step, peer]);
    await page.getByRole("dialog").getByText(text).first().waitFor({ timeout: 3000 });
  }
  await page.getByRole("button", { name: "Terminé" }).click();
  await page.evaluate(() => {
    const states = ["preparing", "queued", "waiting", "running", "paused", "completed", "failed", "cancelled", "asking"];
    window.live = states.map((state, i) => ({ id: String(i), direction: state === "asking" ? "received" : i % 2 ? "sent" : "received", peerId: "d1", peerName: "Laptop", name: `${state}.zip`, roots: 2, files: 3, bytes: 5e8, done: 2e8, speed: 3e7, secondsLeft: 10, state, pausedHere: false, error: state === "failed" ? "peerDiskFull" : null }));
    window.fire("transfers-changed");
  });
  await page.getByRole("alertdialog").getByText("Laptop veut vous envoyer des fichiers").waitFor({ timeout: 3000 });
  await page.keyboard.press("Escape");
  assert.ok(await page.getByRole("alertdialog").isVisible(), "Escape is not an answer");
  await page.evaluate(() => { window.live.pop(); window.fire("transfers-changed"); });
  await page.getByRole("button", { name: "Transfert", exact: true }).click();
  await page.getByText("Pas assez de place").or(page.getByText("Il n’y a pas assez de place")).waitFor({ timeout: 3000 });
  if (process.env.SHOTS) await page.screenshot({ path: `${process.env.SHOTS}/chromium-live.png`, fullPage: true });
  await page.evaluate(() => window.fire("close-asked"));
  await page.getByText("Fermer TekaDrop maintenant").waitFor({ timeout: 3000 });
  await page.keyboard.press("Escape");
  assert.deepEqual(errors, []);

  // A page that breaks must leave the rest of the window usable.
  await page.evaluate(() => {
    const { invoke } = window.__TAURI_INTERNALS__;
    window.__TAURI_INTERNALS__.invoke = (cmd, args) => (cmd === "clipboard_list" ? Promise.resolve([null]) : invoke(cmd, args));
  });
  await page.keyboard.press("Escape");
  await page.getByRole("button", { name: "Presse-papiers", exact: true }).click();
  await page.getByText("Cette page a cessé de fonctionner").waitFor({ timeout: 3000 });
  await page.getByRole("button", { name: "Appareils", exact: true }).click();
  await page.getByRole("heading", { level: 1, name: "Appareils" }).waitFor({ timeout: 3000 });
  console.log("all pages work");
} catch (error) {
  console.log("FAIL", error.message.split("\n").slice(0, 4).join(" "), error.stack.match(/chromium.mjs:\d+/)?.[0], "\npage errors:", errors);
  process.exitCode = 1;
} finally {
  await browser.close();
  await server.close();
}
