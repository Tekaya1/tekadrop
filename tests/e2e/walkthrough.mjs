// Uses the real app like a person would. Linux, inside an X display:
//   npm run build && cargo build --release -p tekadrop --features tauri/custom-protocol
//   dbus-run-session xvfb-run -a -s "-screen 0 1400x900x24" sh -c 'openbox & npm run e2e'
// Needs: tauri-driver, WebKitWebDriver, xdotool, xclip, openbox.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { sh, sleep, start } from "./driver.mjs";

const home = mkdtempSync(join(tmpdir(), "tekadrop-e2e-"));
const shots = process.env.SHOTS ?? join(home, "shots");
mkdirSync(shots, { recursive: true });
for (const d of ["data", "config", "cache", "files/Photos/2026", "Downloads"]) mkdirSync(join(home, d), { recursive: true });
writeFileSync(join(home, "files/report.pdf"), Buffer.alloc(3_400_000));
writeFileSync(join(home, "files/Photos/a.jpg"), Buffer.alloc(2_000_000));
writeFileSync(join(home, "files/Photos/2026/b.jpg"), Buffer.alloc(1_500_000));
const env = { HOME: home, XDG_DATA_HOME: join(home, "data"), XDG_CONFIG_HOME: join(home, "config"), XDG_CACHE_HOME: join(home, "cache"), LANG: "en_US.UTF-8" };
const binary = join(process.cwd(), "target/release/tekadrop");
const shot = (name) => app.shot(join(shots, `${name}.png`));
const clip = (text) => sh("xclip", ["-selection", "clipboard", "-i"], { input: text, stdio: ["pipe", "ignore", "ignore"] });
const readClip = () => sh("xclip", ["-selection", "clipboard", "-o"]);
const CTRL = "\uE009", ENTER = "\uE007";

/** Types a path into the open system dialog. */
async function dialog(path) {
  await sleep(1200);
  sh("xdotool", ["key", "ctrl+l"]);
  await sleep(200);
  sh("xdotool", ["type", "--delay", "8", path]);
  await sleep(300);
  // Drop the "/" GTK suggests, or it goes into the folder instead of choosing it.
  sh("xdotool", ["key", "Delete"]);
  if (process.env.DEBUG_DIALOG) sh("import", ["-window", "root", join(shots, `dialog-${Date.now()}.png`)]);
  // The folder dialog can need a second Return: one to go there, one to choose.
  for (let i = 0; i < 4; i++) {
    await sleep(500);
    if (sh("xdotool", ["getactivewindow", "getwindowname"]).trim() === "TekaDrop") return;
    sh("xdotool", ["key", "Return"]);
  }
  await sleep(500);
}

let app, passed = 0;
async function step(name, work) {
  try { await work(); passed++; console.log("ok  ", name); }
  catch (error) { console.log("FAIL", name, "\n    ", error.message); process.exitCode = 1; await shot(`fail-${name.replace(/\W+/g, "-")}`).catch(() => {}); }
}

app = await start(binary, env);
const composer = "//form//textarea";

await step("first start asks for a name and colour", async () => {
  await app.text("Set up this device");
  await app.clear("//input[@maxlength]");
  await app.type("//input[@maxlength]", "Office PC");
  await app.button("Sky");
  await sleep(700);
  await shot("01-welcome");
  await app.button("Apricot");
  await app.button("Start using TekaDrop");
  await app.text("Nothing connected");
  await shot("02-overview-empty");
});
await step("every page opens, by click and by keyboard", async () => {
  for (const [label, title] of [["Transfer", "Transfer"], ["Clipboard", "Clipboard"], ["Personal inbox", "Personal inbox"], ["Devices", "Devices"], ["History", "History"], ["Settings", "Settings"]]) {
    await app.button(label);
    await app.find(`//main//h1[.="${title}"]`);
  }
  await app.keys(CTRL, "6");
  await app.find('//main//h1[.="History"]');
  await app.text("No transfer yet");
  await shot("03-history-empty");
});
await step("inbox keeps notes, links and snippets", async () => {
  await app.button("Personal inbox");
  await app.type(composer, "Call the garage about the brakes #car #monday");
  await app.keys(CTRL, ENTER);
  await app.find('//li//button[normalize-space(.)="#car"]');
  await app.type(composer, "https://www.rust-lang.org/learn");
  await app.button("Save");
  await app.find('//li//span[.="rust-lang.org"]');
  await app.click("//form//button[@role='switch']");
  await app.type(composer, "ffmpeg -i in.mov \\\uE007  -c:v libx264 out.mp4");
  await app.button("Save");
  await app.find("//li//pre");
  assert.equal(await app.run("return document.querySelector('li pre').textContent"), "ffmpeg -i in.mov \\\n  -c:v libx264 out.mp4");
  await app.type(composer, "Réserver l'hôtel à Sousse #été");
  await app.button("Save");
  await app.find('//li//button[normalize-space(.)="#été"]');
  await shot("04-inbox");
});
await step("inbox search, favorite, edit, copy, delete", async () => {
  const search = "//input[@aria-label='Search your inbox']";
  await app.type(search, "hotel");
  await app.gone("//li//pre");
  await app.click("//li//button[@aria-label='Add to favorites']");
  await app.button("Clear search");
  await app.button("Favorites");
  await app.gone("//li//pre");
  await app.click("//li//button[@aria-label='Edit']");
  await app.type("//div[@role='dialog']//input", " travel");
  await shot("05-edit");
  await app.click("//div[@role='dialog']//button[.='Save']");
  await app.find('//li//button[normalize-space(.)="#travel"]');
  await app.click("//li//button[@aria-label='Copy']");
  await app.text("Copied");
  assert.equal(readClip(), "Réserver l'hôtel à Sousse #été");
  await app.button("All");
  await app.find("//li//pre");
  await app.click("(//li[.//pre])//button[@aria-label='Delete']");
  await app.click("//div[@role='alertdialog']//button[.='Delete']");
  await app.gone("//li//pre");
});
await step("inbox export writes the chosen file", async () => {
  await app.button("Export");
  await app.click("//*[@role='menuitem'][contains(.,'Markdown')]");
  const target = join(home, "Downloads/inbox.md");
  await sleep(1200);
  sh("xdotool", ["key", "ctrl+a"]);
  sh("xdotool", ["type", "--delay", "8", target]);
  await sleep(300);
  sh("xdotool", ["key", "Return"]);
  await app.text("Inbox exported");
  assert.match(readFileSync(target, "utf8"), /<https:\/\/www\.rust-lang\.org\/learn>/);
});
await step("clipboard is saved only on request", async () => {
  await app.button("Clipboard");
  await app.text("Nothing saved");
  clip("IBAN reminder: ask Leila");
  await sleep(500);
  await app.text("Nothing saved");
  await app.button("Save what I copied");
  await app.find("//li//p[.='IBAN reminder: ask Leila']");
  clip("12 rue de Marseille, Tunis");
  await app.button("Save what I copied");
  await app.find("//li//p[.='12 rue de Marseille, Tunis']");
  await app.click("//li[contains(.,'IBAN')]//button[@aria-label='Pin']");
  await app.find("//li[1][contains(.,'IBAN')]//button[@aria-label='Unpin']");
  await app.click("//li[1]//button[@aria-label='Copy']");
  await sleep(300);
  assert.equal(readClip(), "IBAN reminder: ask Leila");
  await shot("06-clipboard");
});
await step("files and folders are measured", async () => {
  await app.button("Transfer");
  await app.button("Choose files");
  await dialog(join(home, "files/report.pdf"));
  await app.find("//li//p[.='report.pdf']");
  await app.button("Choose folders");
  await dialog(join(home, "files/Photos"));
  await app.find("//li//p[.='Photos']");
  await app.text("2 files");
  await app.find("//main//span[contains(normalize-space(.),'3 files, 6.6')]");
await app.find("//main//aside[contains(.,'Pair the device you want to send to')]");
  await shot("07-transfer");
});
await step("a file dragged from another window is added", async () => {
  await app.button("Overview");
  sh("xdotool", ["search", "--name", "^TekaDrop$", "windowmove", "%@", "250", "20"]);
  writeFileSync(join(home, "files/dropped.txt"), "dropped");
  const source = spawn(process.env.GTK_PYTHON ?? "python3", ["tests/e2e/drag_source.py", join(home, "files/dropped.txt")], { stdio: "ignore" });
  try {
    await sleep(1500);
    const move = (x, y) => sh("xdotool", ["mousemove", String(x), String(y)]);
    move(60, 760); await sleep(200);
    sh("xdotool", ["mousedown", "1"]);
    for (const [x, y] of [[80, 750], [120, 700], [260, 600], [420, 450], [700, 300], [710, 305]]) { await sleep(120); move(x, y); }
    await app.text("Let go to add them");
    await shot("16-dragging");
    sh("xdotool", ["mouseup", "1"]);
    await app.find("//li//p[.='dropped.txt']");
    await app.click("//li[contains(.,'dropped.txt')]//button");
    await app.gone("//li//p[.='dropped.txt']");
  } finally { sh("xdotool", ["mouseup", "1"]); source.kill(); }
});
await step("command bar finds pages and notes", async () => {
  await app.keys(CTRL, "k");
  await app.type("//input[@cmdk-input]", "garage");
  await app.find("//*[@cmdk-item][contains(.,'brakes')]");
  await shot("08-command");
  await app.click("//*[@cmdk-item][contains(.,'brakes')]");
  await app.find('//main//h1[.="Personal inbox"]');
  await app.gone('//li//span[.="rust-lang.org"]');
  await app.button("Clear search");
});
await step("overview shows the real data", async () => {
  await app.button("Overview");
  await app.text("3 files are ready to send");
  await app.find("//main//section//button[contains(.,'hôtel')]");
  await app.find("//main//section//button[contains(.,'IBAN')]");
  await shot("09-overview");
});
await step("device can be renamed and recoloured", async () => {
  await app.button("Devices");
  await app.button("Rename");
  await app.clear("//input[@aria-label='Device name']");
  await app.type("//input[@aria-label='Device name']", "Bureau");
  await app.button("Save");
  await app.find("//aside//span[.='Bureau']");
  await app.button("Mint");
  await sleep(300);
  assert.equal(await app.run("return document.documentElement.dataset.tone"), "mint");
  await shot("10-devices");
});
await step("settings: autostart, folder, language, theme", async () => {
  await app.button("Settings");
  await app.click("//button[@aria-label='Start TekaDrop with the computer']");
  await app.find("//button[@aria-label='Start TekaDrop with the computer'][@data-state='checked']");
  assert.ok(readdirSync(join(home, ".config/autostart")).length === 1);
  await app.click("//button[@aria-label='Start TekaDrop with the computer']");
  await app.find("//button[@aria-label='Start TekaDrop with the computer'][@data-state='unchecked']");
  assert.equal(readdirSync(join(home, ".config/autostart")).length, 0);
  await app.button("Change");
  await dialog(join(home, "Downloads"));
  await app.find(`//main//p[.="${join(home, "Downloads")}"]`);
  await shot("11-settings");
  await app.button("Français");
  await app.find('//main//h1[.="Réglages"]');
  await app.button("Clair");
  await sleep(300);
  await shot("12-settings-fr-light");
  await app.button("Accueil");
  await shot("13-overview-fr-light");
  await app.button("Boîte personnelle");
  await shot("14-inbox-fr-light");
});
await step("small window keeps everything inside", async () => {
  await app.size(680, 560);
  for (const page of ["Accueil", "Transfert", "Presse-papiers", "Boîte personnelle", "Appareils", "Historique", "Réglages"]) {
    await app.button(page);
    await sleep(200);
    assert.equal(await app.run("const m=document.querySelector('main');return m.scrollWidth<=m.clientWidth"), true, `${page} overflows`);
    if (page === "Accueil") await shot("15-small");
  }
  await app.size(1120, 740);
});
await step("everything is still there after a restart", async () => {
  await app.stop();
  app = await start(binary, env);
  await app.find("//aside//span[.='Bureau']");
  assert.equal(await app.run("return document.documentElement.dataset.theme + document.documentElement.lang"), "lightfr");
  await app.button("Boîte personnelle");
  await app.find('//li//span[.="rust-lang.org"]');
});
await step("deleting everything needs a confirmation", async () => {
  await app.button("Réglages");
  await app.button("Supprimer la boîte personnelle");
  await app.click("//div[@role='alertdialog']//button[.='Annuler']");
  await app.button("Supprimer la boîte personnelle");
  await app.click("//div[@role='alertdialog']//button[.='Supprimer']");
  await app.text("Supprimé");
  await app.button("Boîte personnelle");
  await app.text("Votre boîte est vide");
});
await step("the interface cannot reach what it should not", async () => {
  const tryInvoke = (cmd, args) => app.run(
    "window.__r=null;window.__TAURI_INTERNALS__.invoke(arguments[0],arguments[1]).then(()=>window.__r='allowed',e=>window.__r='refused: '+JSON.stringify(e))", cmd, args,
  ).then(() => sleep(300)).then(() => app.run("return window.__r"));
  for (const [cmd, args] of [
    ["plugin:opener|open_path", { path: "/etc/passwd" }],
    ["plugin:opener|open_url", { url: "file:///etc/passwd" }],
    ["plugin:dialog|open", { options: {} }],
    ["plugin:autostart|enable", {}],
    ["settings_update", { patch: { downloadDir: "/etc" } }],
  ]) assert.match(await tryInvoke(cmd, args), /^refused/, cmd);
});
await step("the log holds no personal text", async () => {
  await app.stop();
  const data = join(home, "data/app.tekadrop.desktop");
  assert.ok(existsSync(join(data, "tekadrop.db")));
  const log = readdirSync(join(data, "logs")).map((f) => readFileSync(join(data, "logs", f), "utf8")).join("");
  assert.match(log, /started/);
  for (const secret of ["garage", "IBAN", "report.pdf", "Photos", home]) assert.ok(!log.includes(secret), secret);
});
await app.stop();
console.log(`${passed} steps passed. Screenshots: ${shots}`);
