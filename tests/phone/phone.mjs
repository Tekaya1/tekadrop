// The Android app against a real TekaDrop window on the computer. Real here: the
// phone engine as an ARM program (under qemu), the interface at phone size,
// the network between the two, the QR code, the PC. Not real: the Java part.
//   tests/e2e/two-networks.sh; then as walkthrough.mjs: node tests/phone/phone.mjs
//   ENGINE="qemu-aarch64 .../tekadrop-phone"
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { createHash, randomFillSync } from "node:crypto";
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createInterface } from "node:readline";
import { chromium } from "playwright";
import { preview } from "vite";
import { sh, sleep, start } from "../e2e/driver.mjs";

const shots = process.env.SHOTS ?? mkdtempSync(join(tmpdir(), "phone-shots-"));
mkdirSync(shots, { recursive: true });
const engine = process.env.ENGINE.split(" ");
const folder = mkdtempSync(join(tmpdir(), "tekadrop-phone-"));
const home = mkdtempSync(join(tmpdir(), "tekadrop-two-"));
for (const d of ["data", "config", "cache", "Downloads", "files"]) mkdirSync(join(home, d), { recursive: true });
writeFileSync(join(home, "config/user-dirs.dirs"), 'XDG_DOWNLOAD_DIR="$HOME/Downloads"\n');
const interfaces = join(folder, "interfaces");
const index = sh("ip", ["netns", "exec", "nxb", "cat", "/sys/class/net/nxb0/ifindex"]).trim();
const online = () => writeFileSync(interfaces, `nxb0 ${index} 192.168.77.2 24\n`);
online();
const random = (path, size) => { const data = Buffer.alloc(size); randomFillSync(data); writeFileSync(path, data); return path; };
const hash = (path) => createHash("sha256").update(readFileSync(path)).digest("hex");

// ---- the phone
let relay, page;
const shell = [];
function startEngine() {
  relay = spawn("ip", ["netns", "exec", "nxb", "python3", "tests/phone/relay.py", folder, interfaces, ...engine], { stdio: ["pipe", "pipe", "inherit"] });
  createInterface({ input: relay.stdout }).on("line", (line) => {
    const message = JSON.parse(line);
    if ("shell" in message) shell.push(message);
    else if (page) void page.evaluate((m) => window.__tekadrop?.(m), message).catch(() => {});
  });
}
/** The engine and what started it (qemu, strace) are one process group. */
function stopEngine() {
  try { process.kill(-Number(readFileSync(join(folder, "engine.pid"), "utf8")), "SIGKILL"); }
  catch (error) { if (error.code !== "ESRCH") throw error; }
}
const toEngine = (message) => relay.stdin.write(JSON.stringify(message) + "\n");
let own = 2 ** 40;
const command = (cmd, args) => toEngine({ id: ++own, cmd, args });
const event = (name, payload) => page.evaluate((m) => window.__tekadrop(m), { event: name, payload });
async function fromShell(kind, check = () => true, ms = 15000) {
  for (const end = Date.now() + ms; Date.now() < end; await sleep(50)) {
    const found = shell.find((m) => m.shell === kind && check(m));
    if (found) return found;
  }
  throw new Error(`the engine never asked for "${kind}"`);
}
startEngine();
const server = await preview({ preview: { port: 4180, strictPort: true } });
const code = join(folder, "camera.mjpeg");
const browser = await chromium.launch({ args: ["--use-fake-ui-for-media-stream", "--use-fake-device-for-media-stream", `--use-file-for-fake-video-capture=${code}`] });
const policy = readFileSync("android/src/app/tekadrop/phone/MainActivity.java", "utf8")
  .match(/POLICY = ([^;]*(?:"[^"]*"[^;]*)*);\n/)[1].match(/"[^"]*"/g).map((part) => JSON.parse(part)).join("");
assert.match(policy, /connect-src 'none'.*frame-src 'none'$/);
const errors = [];
let toPick = [];
/** The same list that Folders.java writes. */
function listFolder(root) {
  const lines = [];
  const look = (path) => {
    for (const item of readdirSync(join(root, ...path), { withFileTypes: true })) {
      const inner = [...path, item.name], full = join(root, ...inner);
      if (item.isDirectory()) { lines.push({ path: inner, folder: true }); look(inner); }
      else lines.push({ path: inner, folder: false, size: statSync(full).size, modified: Math.floor(statSync(full).mtimeMs / 1000) * 1000, uri: "content://test" + full });
    }
  };
  look([]);
  const list = join(folder, "list");
  writeFileSync(list, lines.map((line) => JSON.stringify(line) + "\n").join(""));
  return list;
}
async function openInterface() {
  const context = await browser.newContext({ viewport: { width: 360, height: 740 }, deviceScaleFactor: 2, hasTouch: true, isMobile: true, permissions: ["camera"] });
  page = await context.newPage();
  page.setDefaultTimeout(8000);
  page.on("pageerror", (e) => errors.push(e.message));
  await page.exposeFunction("__call", (text) => {
    const message = JSON.parse(text);
    if (message.cmd !== "outbox_pick") return toEngine(message);
    if (message.args.folders) toEngine({ attach: listFolder(toPick[0]), cmd: "shell_add_folder", args: { name: toPick[0].split("/").pop(), skipped: 0 } });
    else for (const path of toPick) toEngine({ attach: path, cmd: "shell_add_file", args: { name: path.split("/").pop() } });
    void page.evaluate((m) => window.__tekadrop(m), { id: message.id, ok: true });
  });
  await page.addInitScript(() => { window.TekaDropPhone = { call: (m) => void window.__call(m) }; });
  // The same rules for the page as in MainActivity.
  await page.route("**/*", async (route) => {
    const response = await route.fetch();
    await route.fulfill({ response, headers: { ...response.headers(), "Content-Security-Policy": policy } });
  });
  page.on("console", (m) => m.type() === "error" && errors.push(m.text()));
  await page.goto("http://localhost:4180");
}
await fromShell("ready", undefined, 30000);
await openInterface();

const env = { HOME: home, XDG_DATA_HOME: join(home, "data"), XDG_CONFIG_HOME: join(home, "config"), XDG_CACHE_HOME: join(home, "cache"), LANG: "en_US.UTF-8" };
const pc = await start(process.env.PC ?? join(process.cwd(), "target/release/tekadrop"), env);
const shot = (name) => page.screenshot({ path: join(shots, `${name}.png`) });
const tab = (name) => page.getByRole("button", { name, exact: true }).first().click();
const see = (text, ms = 10000) => page.getByText(text).first().waitFor({ timeout: ms });

let passed = 0;
async function step(name, work) {
  try { await work(); passed++; console.log("ok  ", name); }
  catch (error) {
    console.log("FAIL", name, "\n    ", error.message.split("\n").slice(0, 3).join(" "));
    process.exitCode = 1;
    await shot(`fail-${name.replace(/\W+/g, "-")}`).catch(() => {});
    await pc.shot(join(shots, `fail-pc-${name.replace(/\W+/g, "-")}.png`)).catch(() => {});
  }
}

await step("first start on the phone", async () => {
  await see("Set up this device");
  assert.equal(await page.getByRole("textbox").inputValue(), "Galaxy A15");
  await see("Everything stays on this phone.");
  await shot("01-welcome");
  await page.getByRole("radio", { name: "Sky" }).click();
  await tab("Start using TekaDrop");
  await see("Nothing connected");
  await shot("02-overview");
  await pc.clear("//input[@maxlength]");
  await pc.type("//input[@maxlength]", "Office PC");
  await pc.button("Start using TekaDrop");
  await pc.text("Nothing connected");
});
await step("both find each other", async () => {
  await tab("Pair a device");
  await page.getByRole("dialog").getByText("Office PC").waitFor({ timeout: 15000 });
  await shot("03-pair");
  await pc.button("Pair a device");
  // qemu refuses the option that sends to a chosen network (IP_MULTICAST_IF).
  if (engine[0].startsWith("qemu")) return console.log("     (the PC finding the phone needs a run without qemu)");
  await pc.find("//*[@role='dialog']//button[contains(.,'Galaxy A15')][contains(.,'Android 16')]", 15000);
});
await step("scanning the code on the PC pairs them", async () => {
  await pc.text("Valid once");
  await sleep(500);
  await pc.shot(join(shots, "pc-code.png"));
  // The camera sees the screen of the PC, a little small and tilted.
  sh("ffmpeg", ["-y", "-loglevel", "error", "-loop", "1", "-i", join(shots, "pc-code.png"), "-vf",
    "crop=420:420:650:130,rotate=0.12:fillcolor=gray,scale=640:640,format=yuvj420p", "-frames:v", "30", "-r", "10", code]);
  await tab("Scan the code on the PC");
  await pc.text("Pair with Galaxy A15?");
  await see("Now confirm on Office PC");
  await pc.click("//*[@role='dialog']//button[.='Pair']");
  await see("Office PC is paired");
  await shot("04-paired");
  await tab("Done");
  await pc.button("Done");
  await pc.find("//main//button[contains(.,'Galaxy A15')][contains(.,'Connected')]");
  await page.getByRole("main").getByText("Connected", { exact: true }).waitFor();
  await shot("05-connected");
});
await step("photos from the phone reach the PC unchanged", async () => {
  toPick = [random(join(folder, "IMG_1.jpg"), 4_200_000), random(join(folder, "IMG_2.jpg"), 3_100_000), random(join(folder, "Vidéo été.mp4"), 30_000_000)];
  await tab("Transfer");
  await tab("Choose files");
  await see("Vidéo été.mp4");
  await shot("06-ready");
  await tab("Send");
  await pc.button("Accept");
  await see("Completed and verified", 40000);
  await shot("07-sent");
  for (const path of toPick) assert.equal(hash(path), hash(join(home, "Downloads", path.split("/").pop())));
});
await step("a whole folder from the phone reaches the PC", async () => {
  const camera = join(folder, "DCIM/Camera");
  mkdirSync(join(camera, "Été 2026/empty"), { recursive: true });
  const files = [];
  for (let i = 0; i < 60; i++) files.push(random(join(camera, i % 3 ? "" : "Été 2026", `IMG_${100 + i}.jpg`), 20_000 + i * 7001));
  toPick = [camera];
  await tab("Choose a folder");
  await page.locator("li", { hasText: "Camera" }).filter({ hasText: "60 files" }).waitFor();
  await shot("07-folder");
  await tab("Send");
  await pc.button("Accept");
  await page.locator("li[data-state=completed]", { hasText: "Camera" }).waitFor({ timeout: 60000 });
  for (const path of files) assert.equal(hash(path), hash(join(home, "Downloads/Camera", path.slice(camera.length + 1))));
  assert.ok(statSync(join(home, "Downloads/Camera/Été 2026/empty")).isDirectory());
});
await step("a file from the PC reaches the phone", async () => {
  const film = random(join(home, "files/film.mp4"), 60_000_000);
  await pc.button("Transfer");
  await pc.button("Choose files");
  await sleep(1500);
  sh("xdotool", ["key", "ctrl+l"]);
  await sleep(200);
  sh("xdotool", ["type", "--delay", "8", film]);
  for (let i = 0; i < 4; i++) {
    await sleep(500);
    if (sh("xdotool", ["getactivewindow", "getwindowname"]).trim() === "TekaDrop") break;
    sh("xdotool", ["key", "Return"]);
  }
  await pc.button("Send");
  await see("Office PC wants to send you files");
  assert.match((await fromShell("notify", (m) => m.kind === "offer")).text, /Office PC wants to send you film\.mp4/);
  await shot("08-offer");
  await tab("Accept");
  await page.locator("li[data-state=running]").waitFor();
  await shot("09-receiving");
  await fromShell("busy", (m) => m.on);
  await page.locator("li[data-state=completed]", { hasText: "film.mp4" }).waitFor({ timeout: 60000 });
  assert.equal((await fromShell("received")).path, join(folder, "Download/TekaDrop/film.mp4"));
  assert.equal(hash(film), hash(join(folder, "Download/TekaDrop/film.mp4")));
  await page.locator("li", { hasText: "film.mp4" }).getByRole("button", { name: "Show in folder" }).click();
  await fromShell("show", (m) => m.path.endsWith("film.mp4") && !m.folder);
});
await step("clipboard in both directions", async () => {
  const copy = (text) => sh("xclip", ["-selection", "clipboard", "-i"], { input: text, stdio: ["pipe", "ignore", "ignore"] });
  const paste = () => { try { return sh("xclip", ["-selection", "clipboard", "-o"]); } catch { return ""; } };
  await tab("Clipboard");
  await page.getByRole("switch", { name: "Share what I copy" }).click();
  await page.getByRole("checkbox", { name: "Office PC" }).click();
  await fromShell("settings", (m) => m.sharing);
  await pc.button("Devices");
  await pc.button("Share the clipboard: Galaxy A15");
  await sleep(700);
  copy("from the PC é");
  await fromShell("clipboard", (m) => m.text === "from the PC é");
  command("shell_copied", { text: "from the phone\nline 2", secret: false });
  for (let i = 0; i < 100 && paste() !== "from the phone\nline 2"; i++) await sleep(50);
  assert.equal(paste(), "from the phone\nline 2");
  command("shell_copied", { text: "hunter2", secret: true });
  await see("this looks like a secret");
  await sleep(500);
  assert.equal(paste(), "from the phone\nline 2");
  await shot("10-clipboard");
});
await step("pictures on the clipboard in both directions", async () => {
  const pixels = (path) => sh("convert", [path, "-alpha", "on", "-format", "%#", "info:"]);
  const [one, two] = [join(home, "one.png"), join(folder, "two.png")];
  sh("convert", ["-size", "1280x720", "plasma:tomato-steelblue", "-depth", "8", one]);
  sh("convert", ["-size", "900x1600", "plasma:gold-green", "-depth", "8", two]);
  await page.getByRole("switch", { name: "Save everything I copy" }).click();
  await sleep(300);
  sh("xclip", ["-selection", "clipboard", "-t", "image/png", "-i", one], { stdio: "ignore" });
  const came = await fromShell("clipboard_picture");
  assert.equal(pixels(join(folder, "data/clip", came.name)), pixels(one));
  await page.getByRole("img", { name: "Picture, 1280 × 720" }).waitFor();
  toEngine({ attach: two, cmd: "shell_copied_picture", args: { secret: false } });
  const back = join(home, "back.png");
  for (let i = 0; ; i++) {
    try { sh("sh", ["-c", `xclip -selection clipboard -t image/png -o > ${back}`]); if (pixels(back) === pixels(two)) break; } catch { /* still the old content */ }
    assert.ok(i < 60, "the picture never reached the PC");
    await sleep(150);
  }
  await page.getByRole("img", { name: "Picture, 900 × 1600" }).waitFor();
  await sleep(1200);
  assert.equal(await page.locator("main li img").count(), 2, "nothing comes back");
  await page.locator("main").evaluate((e) => e.scrollTo(0, 420));
  await sleep(200);
  await shot("10-pictures");
  await page.locator("li", { hasText: "1280 × 720" }).getByRole("button", { name: "Copy" }).click();
  await fromShell("clipboard_picture", (m) => m.name !== came.name);
  // Saved by hand on the PC, and sent again from its list.
  await pc.button("Clipboard");
  await pc.button("Save what I copied");
  await pc.find("//main//li//img[contains(@alt,'900 × 1600')]");
  await pc.shot(join(shots, "pc-pictures.png"));
  await pc.click("//main//li//button[@aria-label='Copy']");
  await page.getByRole("switch", { name: "Save everything I copy" }).click();
});
await step("inbox, and text from the share button", async () => {
  await event("shared-text", "https://www.rust-lang.org/learn");
  assert.equal(await page.locator("form textarea").inputValue(), "https://www.rust-lang.org/learn");
  await page.getByRole("combobox", { name: "Send to" }).click();
  await page.getByRole("option", { name: "Office PC" }).click();
  await page.locator("form").getByRole("button", { name: "Send", exact: true }).click();
  await see("On Office PC");
  await pc.button("Personal inbox");
  await pc.find("//li[contains(.,'rust-lang.org')][contains(.,'Galaxy A15')]");
  await pc.type("//form//textarea", "Buy a phone case #shopping");
  await pc.button("Send to");
  await pc.click("//*[@role='option'][contains(.,'Galaxy A15')]");
  await sleep(400); // the list of devices closes first
  await pc.click("//form//button[.='Send']");
  await see("Buy a phone case");
  await fromShell("notify", (m) => m.kind === "message");
  await shot("11-inbox");
  await page.locator("li", { hasText: "rust-lang.org" }).getByRole("button", { name: "Open link" }).click();
  await fromShell("open", (m) => m.url === "https://www.rust-lang.org/learn");
});
await step("Wi-Fi off and on", async () => {
  await tab("Devices");
  sh("ip", ["link", "set", "nxa0", "down"]);
  writeFileSync(interfaces, "");
  command("shell_network", {});
  await page.getByRole("main").getByText("Not connected").waitFor({ timeout: 25000 });
  sh("ip", ["link", "set", "nxa0", "up"]);
  online();
  await sleep(1500);
  command("shell_network", {});
  await page.getByRole("main").getByText("Connected", { exact: true }).waitFor({ timeout: 20000 });
  await shot("12-devices");
});
await step("the engine ends and comes back with its trust", async () => {
  relay.kill("SIGKILL");
  stopEngine();
  await sleep(700);
  shell.length = 0;
  startEngine();
  await fromShell("ready", undefined, 30000);
  await page.context().close();
  await openInterface();
  await page.getByRole("main").getByText("Connected", { exact: true }).waitFor({ timeout: 25000 });
  await tab("Personal inbox");
  await see("Buy a phone case");
});
await step("every page fits a small phone, in French and light", async () => {
  await tab("Settings");
  await shot("13-settings");
  assert.equal(await page.getByText("Start TekaDrop with the computer").count(), 0);
  await tab("Français");
  await tab("Clair");
  for (const width of [360, 320]) {
    await page.setViewportSize({ width, height: 640 });
    for (const name of ["Accueil", "Transfert", "Boîte personnelle", "Presse-papiers", "Appareils", "Historique", "Réglages"]) {
      await tab(name);
      await sleep(200);
      const wide = await page.evaluate(() => {
        const main = document.querySelector("main");
        if (main.scrollWidth <= main.clientWidth) return null;
        return [...main.querySelectorAll("*")].filter((e) => e.getBoundingClientRect().right > main.clientWidth + 1).slice(0, 3).map((e) => e.className || e.tagName);
      });
      assert.equal(wide, null, `${name} at ${width}: ${wide}`);
      if (width === 360) await shot(`fr-${name.replace(" ", "-")}`);
    }
  }
  assert.equal(await page.getByText("ordinateur").count(), 0, "a phone is not a computer");
});
await step("the back button closes, goes home, then leaves", async () => {
  await tab("Appareils");
  await tab("Associer un appareil");
  await page.getByRole("dialog").waitFor();
  assert.equal(await page.evaluate(() => window.__tekadropBack()), true);
  await page.getByRole("dialog").waitFor({ state: "detached" });
  assert.equal(await page.evaluate(() => window.__tekadropBack()), true);
  await page.getByRole("heading", { level: 1, name: /Bon/ }).waitFor();
  assert.equal(await page.evaluate(() => window.__tekadropBack()), false);
});
await step("no errors, and no personal text in the log", async () => {
  assert.deepEqual(errors, []);
  const log = readFileSync(join(folder, "data/tekadrop.log"), "utf8");
  for (const secret of ["IMG_1", "Camera", "film", "Office", "phone case", "hunter2", "tekadrop://"]) assert.ok(!log.includes(secret), secret);
  assert.deepEqual(readdirSync(join(folder, "Download/TekaDrop")), ["film.mp4"]);
});
await pc.stop();
relay.kill();
stopEngine();
await browser.close();
await server.close();
console.log(`${passed} steps passed. Screenshots: ${shots}`);
process.exit();
