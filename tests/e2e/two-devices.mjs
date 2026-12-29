// Two real TekaDrop windows on two networks joined by a cable (Linux, as root):
//   tests/e2e/two-networks.sh
// Then like walkthrough.mjs, with `npm run e2e:two`.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { createHash } from "node:crypto";
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { randomFillSync } from "node:crypto";
import { sh, sleep, start } from "./driver.mjs";

const binary = join(process.cwd(), "target/release/tekadrop");
const shots = process.env.SHOTS ?? mkdtempSync(join(tmpdir(), "tekadrop-shots-"));
mkdirSync(shots, { recursive: true });

function home(bus) {
  const dir = mkdtempSync(join(tmpdir(), "tekadrop-two-"));
  for (const d of ["data", "config", "cache", "Downloads", "files/Photos/2026"]) mkdirSync(join(dir, d), { recursive: true });
  writeFileSync(join(dir, "config/user-dirs.dirs"), 'XDG_DOWNLOAD_DIR="$HOME/Downloads"\n');
  // Its own message bus, or the second app would only wake the first.
  const [address] = sh("dbus-daemon", ["--session", "--fork", "--print-address", `--address=unix:path=${join(dir, bus)}`]).split("\n");
  return { dir, env: { HOME: dir, XDG_DATA_HOME: join(dir, "data"), XDG_CONFIG_HOME: join(dir, "config"), XDG_CACHE_HOME: join(dir, "cache"), DBUS_SESSION_BUS_ADDRESS: address, LANG: "en_US.UTF-8" } };
}
const A = home("a"), B = home("b");
const random = (path, size) => { const data = Buffer.alloc(size); randomFillSync(data); writeFileSync(path, data); };
random(join(A.dir, "files/holiday.mp4"), 1_500_000_000);
random(join(A.dir, "files/report.pdf"), 3_400_000);
random(join(A.dir, "files/Photos/beach.jpg"), 2_000_000);
random(join(A.dir, "files/Photos/2026/new year.jpg"), 1_000_000);
const hash = (path) => createHash("sha256").update(readFileSync(path)).digest("hex");
const cable = (state) => sh("ip", ["link", "set", "nxa0", state]);

async function pick(app, button, path) {
  await app.button(button);
  await sleep(1500);
  sh("xdotool", ["key", "ctrl+l"]);
  await sleep(200);
  sh("xdotool", ["type", "--delay", "8", path]);
  await sleep(300);
  sh("xdotool", ["key", "Delete"]);
  for (let i = 0; i < 4; i++) {
    await sleep(500);
    if (sh("xdotool", ["getactivewindow", "getwindowname"]).trim() === "TekaDrop") return;
    sh("xdotool", ["key", "Return"]);
  }
}

// The second computer has a screen and so a clipboard of its own.
const screenB = ":77";
const xvfb = spawn("Xvfb", [screenB, "-screen", "0", "1400x900x24"], { stdio: "ignore" });
await sleep(800);
const wmB = spawn("openbox", [], { stdio: "ignore", env: { ...process.env, DISPLAY: screenB } });
B.env.DISPLAY = screenB;
const onB = { env: { ...process.env, DISPLAY: screenB } };
const copy = (text, where = {}) => sh("xclip", ["-selection", "clipboard", "-i"], { input: text, stdio: ["pipe", "ignore", "ignore"], ...where });
const paste = (where = {}) => { try { return sh("xclip", ["-selection", "clipboard", "-o"], { stdio: ["ignore", "pipe", "ignore"], ...where }); } catch { return ""; } };
async function pasted(text, where) {
  for (let i = 0; i < 100; i++) { if (paste(where) === text) return; await sleep(50); }
  assert.equal(paste(where), text);
}

let passed = 0;
async function step(name, work) {
  try { await work(); passed++; console.log("ok  ", name); }
  catch (error) {
    console.log("FAIL", name, "\n    ", error.message);
    process.exitCode = 1;
    for (const [x, app] of [["a", a], ["b", b]]) await app.shot(join(shots, `fail-${x}-${name.replace(/\W+/g, "-")}.png`)).catch(() => {});
  }
}
const inB = { port: 4454, inside: ["ip", "netns", "exec", "nxb"] };
let b = await start(binary, B.env, inB);
let a = await start(binary, A.env);
const both = (name) => Promise.all([a.shot(join(shots, `two-${name}-a.png`)), b.shot(join(shots, `two-${name}-b.png`))]);
const setup = async (app, name, color) => {
  await app.clear("//input[@maxlength]");
  await app.type("//input[@maxlength]", name);
  await app.button(color);
  await app.button("Start using TekaDrop");
  await app.text("Nothing connected");
};
const live = (state, ms) => ["//li[@data-state='" + state + "']", ms];

await step("both start, and pairing opens on both", async () => {
  await setup(a, "Office PC", "Apricot");
  await setup(b, "Laptop", "Mint");
  await a.button("Pair a device");
  await a.find("//*[@role='dialog']//*[@role='img']");
});
await step("they find each other on the network", async () => {
  await a.find("//*[@role='dialog']//button[contains(.,'Laptop')]", 15000);
  await a.click("//*[@role='dialog']//button[contains(.,'Laptop')]");
  await a.text("The other device is not ready");
  await a.button("Try again");
  await b.button("Pair a device");
  await b.find("//*[@role='dialog']//button[contains(.,'Office PC')]", 15000);
  await sleep(300);
  await both("nearby");
});
await step("the same digits on both, and both confirm", async () => {
  await a.click("//*[@role='dialog']//button[contains(.,'Laptop')]");
  await Promise.all([a.find("//*[@data-digits]"), b.find("//*[@data-digits]")]);
  const read = (app) => app.run("return document.querySelector('[data-digits]').dataset.digits");
  const [x, y] = await Promise.all([read(a), read(b)]);
  assert.match(x, /^\d{6}$/);
  assert.equal(x, y);
  await both("digits");
  await a.button("Yes, same number");
  await a.text("Now confirm on Laptop");
  await b.button("Yes, same number");
  await Promise.all([a.text("Laptop is paired"), b.text("Office PC is paired")]);
  await a.button("Done");
  await b.button("Done");
  await Promise.all([a.find("//main//button[contains(.,'Laptop')][contains(.,'Connected')]"), b.find("//main//button[contains(.,'Office PC')][contains(.,'Connected')]")]);
  await both("overview");
});
await step("files wait for consent, then arrive intact", async () => {
  await a.button("Transfer");
  await pick(a, "Choose files", join(A.dir, "files/report.pdf"));
  await a.find("//li//p[.='report.pdf']");
  await pick(a, "Choose folders", join(A.dir, "files/Photos"));
  await a.find("//li//p[.='Photos']");
  await sleep(300);
  await a.shot(join(shots, "two-ready-a.png"));
  await a.button("Send");
  await b.text("Office PC wants to send you files");
  await a.text("Waiting for Laptop to accept");
  assert.deepEqual(readdirSync(join(B.dir, "Downloads")), []);
  await both("offer");
  await b.button("Accept");
  await a.find(...live("completed", 10000));
  await b.find(...live("completed"));
  assert.deepEqual(readdirSync(join(B.dir, "Downloads")).sort(), ["Photos", "report.pdf"]);
  for (const f of ["report.pdf", "Photos/beach.jpg", "Photos/2026/new year.jpg"]) assert.equal(hash(join(A.dir, "files", f)), hash(join(B.dir, "Downloads", f)), f);
});
let speed = 0;
await step("a large file: pause, resume, cable out and in again", async () => {
  await pick(a, "Choose files", join(A.dir, "files/holiday.mp4"));
  await a.button("Send");
  await b.button("Accept");
  await b.find(...live("running"));
  await sleep(900);
  await b.button("Pause");
  await a.text("Paused by Laptop");
  await both("paused");
  await b.button("Resume");
  await a.find(...live("running"));
  await sleep(700);
  await both("running");
  cable("down");
  await Promise.all([a.find(...live("waiting", 25000)), b.find(...live("waiting", 25000))]);
  await both("cut");
  cable("up");
  const from = Date.now();
  await Promise.all([a.gone("//li[@data-state!='completed']", 60000), b.gone("//li[@data-state!='completed']", 60000)]);
  console.log(`     finished ${((Date.now() - from) / 1000).toFixed(1)} s after the cable came back`);
  assert.equal(hash(join(A.dir, "files/holiday.mp4")), hash(join(B.dir, "Downloads/holiday.mp4")));
  assert.deepEqual(readdirSync(join(B.dir, "Downloads")).sort(), ["Photos", "holiday.mp4", "report.pdf"]);
});
await step("trusted device without questions, and speed", async () => {
  await b.button("Devices");
  await b.click("//button[@role='switch'][starts-with(@aria-label,'Accept its files')]");
  await sleep(300);
  await b.shot(join(shots, "two-devices-b.png"));
  await pick(a, "Choose files", join(A.dir, "files/holiday.mp4"));
  const from = Date.now();
  await a.button("Send");
  await sleep(600);
  await a.gone("//li[@data-state!='completed']", 90000);
  speed = 1500 / ((Date.now() - from) / 1000);
  console.log(`     1.5 GB at about ${speed.toFixed(0)} MB/s, encrypted and verified`);
  assert.ok(readdirSync(join(B.dir, "Downloads")).includes("holiday (2).mp4"), "never overwritten");
});
await step("history on both sides", async () => {
  await b.button("History");
  await b.find("//tr[contains(.,'report.pdf')][contains(.,'+1')][contains(.,'Verified')]");
  await b.shot(join(shots, "two-history-b.png"));
  await a.button("History");
  await a.find("//tr[contains(.,'report.pdf')]");
  assert.equal(await a.run("return document.querySelectorAll('tbody tr').length"), 3);
});
await step("clipboard: off, then only with both devices agreeing", async () => {
  copy("nobody shares yet");
  await sleep(700);
  assert.notEqual(paste(onB), "nobody shares yet");
  await a.button("Clipboard");
  await a.button("Share what I copy");
  await a.click("//button[@role='checkbox'][contains(.,'Laptop')]");
  await a.find("//button[@role='checkbox'][@aria-checked='true']");
  copy("one side only");
  await a.text("Laptop does not accept it yet");
  assert.notEqual(paste(onB), "one side only");
  await b.button("Devices");
  await b.button("Share the clipboard: Office PC");
  await sleep(600);
  copy("Rendez-vous à 18 h\ndeuxième ligne");
  await pasted("Rendez-vous à 18 h\ndeuxième ligne", onB);
  copy("and back again", onB);
  await pasted("and back again");
  // Nothing bounces between the two.
  await sleep(1500);
  assert.equal(paste(), "and back again");
  assert.equal(paste(onB), "and back again");
  await a.shot(join(shots, "two-clipboard-a.png"));
});
await step("clipboard: secrets stay, history shows the origin", async () => {
  await a.button("Save everything I copy");
  await sleep(300);
  copy("4111 1111 1111 1111");
  await a.text("this looks like a secret");
  await sleep(500);
  assert.equal(paste(onB), "and back again");
  copy("from the laptop", onB);
  await a.find("//li[contains(.,'from the laptop')][contains(.,'Laptop')]");
  assert.equal(await a.run("return document.body.innerText.includes('4111')"), false);
});
await step("inbox: a note goes to the other device", async () => {
  await a.button("Personal inbox");
  await a.type("//form//textarea", "Buy a printer cable #office");
  await a.button("Send to");
  await a.click("//*[@role='option'][contains(.,'Laptop')]");
  await a.click("//form//button[.='Send']");
  await a.text("On Laptop");
  await b.button("Personal inbox");
  await b.find("//li[contains(.,'Buy a printer cable')][contains(.,'Office PC')]");
  await b.find("//li[contains(.,'holiday.mp4')]//button[@aria-label='Show in folder']");
  await both("inbox");
});
await step("closing the window keeps the laptop receiving", async () => {
  sh("xdotool", ["search", "--onlyvisible", "--name", "^TekaDrop$", "windowactivate", "--sync"], onB);
  sh("xdotool", ["key", "alt+F4"], onB);
  await sleep(800);
  assert.throws(() => sh("xdotool", ["search", "--onlyvisible", "--name", "^TekaDrop$"], { ...onB, stdio: "pipe" }));
  await a.type("//form//textarea", "Sent while the window was closed");
  await a.button("Send to");
  await a.click("//*[@role='option'][contains(.,'Laptop')]");
  await a.click("//form//button[.='Send']");
  await a.find("//li[contains(.,'Sent while')][contains(.,'On Laptop')]");
  copy("still in sync");
  await pasted("still in sync", onB);
  // Starting it again only brings the window back.
  sh("ip", ["netns", "exec", "nxb", binary], { env: { ...process.env, ...B.env }, stdio: "ignore", timeout: 8000 });
  await sleep(800);
  assert.ok(sh("xdotool", ["search", "--onlyvisible", "--name", "^TekaDrop$"], onB).trim());
});
await step("a note for a device that is off arrives later", async () => {
  await b.stop();
  await sleep(500);
  await a.type("//form//textarea", "For later");
  await a.button("Send to");
  await a.click("//*[@role='option'][contains(.,'Laptop')]");
  await a.click("//form//button[.='Send']");
  await a.find("//li[contains(.,'For later')][contains(.,'Waiting for Laptop')]");
  b = await start(binary, B.env, inB);
  await a.find("//li[contains(.,'For later')][contains(.,'On Laptop')]", 15000);
  await b.button("Personal inbox");
  await b.find("//li[contains(.,'For later')]");
  await b.button("Overview");
});
await step("a restart keeps the trust and reconnects", async () => {
  await b.stop();
  await a.button("Devices");
  await a.find("//li[contains(.,'Laptop')][contains(.,'Not connected')]", 20000);
  b = await start(binary, B.env, inB);
  await b.find("//main//button[contains(.,'Office PC')][contains(.,'Connected')]", 15000);
  await a.find("//li[contains(.,'Laptop')][contains(.,'Connected')]", 15000);
});
await step("disconnect, connect, remove", async () => {
  await a.button("More actions for Laptop");
  await a.click("//*[@role='menuitem'][.='Disconnect']");
  await b.find("//main//button[contains(.,'Office PC')][contains(.,'Not connected')]", 15000);
  await a.button("Connect");
  await b.find("//main//button[contains(.,'Office PC')][contains(.,'Connected')]", 15000);
  await a.button("More actions for Laptop");
  await a.click("//*[@role='menuitem'][.='Remove device']");
  await a.click("//*[@role='alertdialog']//button[.='Remove device']");
  await a.text("No paired device");
  await b.text("Removed this device");
});
await step("hidden means hidden", async () => {
  await b.button("Settings");
  await b.click("//button[@role='switch'][@aria-label='Show this device on the network']");
  await a.button("Pair a device");
  await a.gone("//*[@role='dialog']//button[contains(.,'Laptop')]", 15000);
});
await step("no log holds names of files, devices or paths", async () => {
  await a.stop();
  await b.stop();
  for (const { dir } of [A, B]) {
    const logs = join(dir, "data/app.tekadrop.desktop/logs");
    const log = readdirSync(logs).map((f) => readFileSync(join(logs, f), "utf8")).join("");
    for (const secret of ["holiday", "report", "Photos", "Laptop", "Office", "printer cable", "Rendez-vous", "4111", dir, "tekadrop://"]) assert.ok(!log.includes(secret), secret);
  }
});
await a.stop();
await b.stop();
wmB.kill();
xvfb.kill();
console.log(`${passed} steps passed. Screenshots: ${shots}`);
