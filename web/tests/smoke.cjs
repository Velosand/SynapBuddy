"use strict";

// GPUI paints into one canvas. Use a fixed viewport, real keyboard / pointer
// events and observable workspace files as the test oracle.
const assert = require("node:assert/strict");
const { mkdirSync, readFileSync } = require("node:fs");
const path = require("node:path");
const { chromium } = require(require.resolve("playwright-core", {
  paths: [path.resolve(__dirname, "../../target/smoke"), __dirname],
}));

const client = path.resolve(__dirname, "../..");
const artifacts = path.join(client, "target/smoke");
const origin = "http://127.0.0.1:8080";
const dist = path.join(client, "web/dist");
const files = new Map([
  ["/", "index.html"],
  ["/synapbuddy.js", "synapbuddy.js"],
  ["/synapbuddy_bg.wasm", "synapbuddy_bg.wasm"],
]);
const prefix = "synapbuddy.v2/";
const manifestKey = prefix + ".synap/workspace.json";
const viewport = { width: 1280, height: 900 };
const ui = {
  create: [108, 88],
  latest: [97, 226],
  previous: [97, 267],
  live: [1176, 29],
  source: [1231, 29],
  table: [272, 230],
  drawing: [272, 176],
  canvas: [272, 270],
  cell: [472, 366],
  penDown: [495, 420],
  penUp: [770, 337],
  cardStart: [555, 391],
  cardEnd: [677, 501],
};
const trace = process.argv.includes("--trace");

async function exercise(page) {
  const errors = [];
  page.on("pageerror", error => errors.push(error.message));
  page.on("console", message => {
    if (/panicked at|RuntimeError:|unreachable executed/.test(message.text())) {
      errors.push(message.text());
    }
  });
  await page.route("**/*", route => {
    const url = new URL(route.request().url());
    const file = files.get(url.pathname);
    if (url.origin !== origin || !file) return route.abort();
    return route.fulfill({ path: path.join(dist, file) });
  });

  const frames = () => page.evaluate(() => new Promise(resolve => {
    let remaining = 4;
    const frame = () => --remaining ? requestAnimationFrame(frame) : resolve();
    requestAnimationFrame(frame);
  }));
  async function shot(name) {
    if (trace) await page.screenshot({ path: path.join(artifacts, `integration-${name}.png`) });
  }
  async function click([x, y]) {
    await page.mouse.click(x, y);
    await frames();
  }
  async function drag([x, y], [toX, toY]) {
    await page.mouse.move(x, y);
    await page.mouse.down();
    await frames();
    await page.mouse.move(toX, toY, { steps: 12 });
    await page.mouse.up();
    await frames();
  }

  async function waitFor(label, read) {
    const deadline = Date.now() + 8000;
    do {
      assert.deepEqual(errors, [], "Application raised a browser error");
      const result = await read();
      if (result) return result;
      await frames();
    } while (Date.now() < deadline);
    throw new Error(`Timed out waiting for ${label}`);
  }

  const snapshot = () => page.evaluate(({ prefix, manifestKey }) => {
    const manifest = JSON.parse(localStorage.getItem(manifestKey));
    if (!manifest) return null;
    const note = localStorage.getItem(prefix + "Notes/" + manifest.active + ".md");
    const assets = {};
    for (const key of Object.keys(localStorage)) {
      if (!key.startsWith(prefix)) continue;
      const filename = key.slice(prefix.length);
      if (/\.(table|drawing|canvas)\.json$/.test(filename)) {
        assets[filename] = JSON.parse(localStorage.getItem(key));
      }
    }
    return { manifest, note, assets };
  }, { prefix, manifestKey });

  async function checkFile(label, test) {
    return waitFor(label, async () => {
      const state = await snapshot();
      if (state && test(state)) return state;
    });
  }

  // Sample an empty part of the sidebar through a screenshot instead of
  // inspecting the browser color scheme, which wouldn't test the GPUI theme.
  async function systemTheme(scheme) {
    const config = readFileSync(path.join(client, `themes/synap-${scheme}.theme.json`));
    const expected = JSON.parse(config).colors.surface.slice(1).match(/../g).map(s => parseInt(s, 16));
    await page.emulateMedia({ colorScheme: scheme });
    await waitFor(`painted ${scheme} system theme`, async () => {
      const png = await page.screenshot({ clip: { x: 30, y: 680, width: 4, height: 4 } });
      const pixel = await page.evaluate(async data => {
        const bytes = Uint8Array.from(atob(data), c => c.charCodeAt(0));
        const bitmap = await createImageBitmap(new Blob([bytes], { type: "image/png" }));
        const ctx = new OffscreenCanvas(4, 4).getContext("2d");
        ctx.drawImage(bitmap, 0, 0);
        bitmap.close();
        return Array.from(ctx.getImageData(1, 1, 1, 1).data);
      }, png.toString("base64"));
      return expected.every((value, i) => Math.abs(pixel[i] - value) <= 2);
    });
    await shot(scheme);
  }

  await page.goto(origin);
  await page.locator("canvas").first().waitFor({ state: "visible", timeout: 15000 });
  const start = await checkFile("starter workspace", s => s.manifest.notes.length === 1);
  await frames();
  await shot("setup");
  await page.keyboard.press("Escape");
  await waitFor("local mode", () => page.evaluate(() => JSON.parse(localStorage.getItem("synapbuddy.v2/.synap/connection.json"))?.mode === "local"));
  await systemTheme("light");
  await systemTheme("dark");
  await systemTheme("light");

  async function create() {
    const before = await snapshot();
    await click(ui.create);
    const result = await checkFile("new note", ({ manifest }) =>
      manifest.notes.length === before.manifest.notes.length + 1 &&
      !before.manifest.notes.includes(manifest.active));
    return result.manifest.active;
  }

  const first = await create();
  await shot("new");
  await page.keyboard.type("# Browser test", { delay: 20 });
  await checkFile("live edit", s => s.note.endsWith("# Browser test"));
  await click(ui.source);
  await page.keyboard.press("Enter");
  await page.keyboard.insertText("**Unicode** Łódź");
  const typed = await checkFile("source edit", s => s.note.endsWith("# Browser test\n**Unicode** Łódź"));
  await shot("source");
  await click(ui.previous);
  await checkFile("starter note reopened", s => s.manifest.active === start.manifest.active && s.note === start.note);
  await click(ui.latest);
  await checkFile("new note restored", s => s.manifest.active === first && s.note === typed.note);
  await shot("live");
  // Live edits a single continuous document. Triple-click selects the visible
  // heading without the heading delimiter.
  await page.mouse.click(449, 161, {clickCount: 3});
  await frames();
  await page.keyboard.type("Revised", {delay: 20});
  await checkFile("heading safely replaced", s =>
    s.note.endsWith("# Revised\n**Unicode** \u0141\u00f3d\u017a"));
  await shot("edited-heading");
  await page.keyboard.press("Control+End");
  await page.keyboard.press("Enter");
  await page.keyboard.press("Control+b");
  await page.keyboard.type("two words", {delay: 15});
  await page.keyboard.press("Control+b");
  await page.keyboard.type(" normal", {delay: 15});
  await checkFile("multi-word bold", s => s.note.endsWith("**two words** normal"));
  await click(ui.source);
  await page.keyboard.press("Control+z");
  await checkFile("same undo history", s => s.note.endsWith("**two words** norma"));
  await click(ui.live);
  await page.keyboard.press("Control+Shift+z");
  await checkFile("same redo history", s => s.note.endsWith("**two words** normal"));
  await page.mouse.click(99,228,{button:"right"});
  await frames();
  await shot("menu");
  await click([170,247]);
  await page.keyboard.type("Review",{delay:20});
  await page.keyboard.press("Enter");
  await checkFile("rename",s=>s.note.includes("# Review\n"));
  await click([215,228]);
  await click([280,284]);
  const copy = await checkFile("duplicate",s=>s.manifest.notes.length===3 && s.manifest.active!==first);
  await page.mouse.click(99,268,{button:"right"});
  await frames();
  await click([172,440]);
  await checkFile("trash",s=>s.manifest.trash?.includes(first) && s.manifest.active===copy.manifest.active);
  await page.reload();
  await page.locator("canvas").first().waitFor({ state: "visible" });
  await systemTheme("light");
  await frames();
  await click([60,818]);
  await shot("trash");
  await click([790,470]);
  await checkFile("restore",s=>s.manifest.active===first && s.note.includes("# Review\n"));
  await create();
  await page.keyboard.type("- [ ] First", {delay: 15});
  await page.keyboard.press("Enter");
  await page.keyboard.type("Second", {delay: 15});
  await frames();
  await click([408,145]);
  await checkFile("checkbox and list continuation",s=>s.note.endsWith("- [x] First\n- [ ] Second"));
  await shot("checklist");

  async function insert(kind) {
    await create();
    await click(ui[kind]);
    const state = await checkFile(`${kind} reference`, s => s.note.includes("synap:" + kind));
    const filename = Object.keys(state.assets).find(file => state.assets[file].kind === kind);
    assert.ok(filename && state.note.includes(filename), `Missing ${kind} sidecar`);
    await shot(kind);
    return filename;
  }

  const table = await insert("table");
  await click(ui.cell);
  await shot("editing-cell");
  await page.keyboard.type("Plan", { delay: 25 });
  await page.keyboard.press("Enter");
  await checkFile("saved cell", s => s.assets[table].rows[0].values.text === "Plan");
  await shot("table-saved");

  const owner = await create();
  await page.keyboard.type("Project map", {delay: 15});
  await page.keyboard.press("Enter");
  await page.keyboard.type("Body text", {delay: 15});
  const plain = await checkFile("plain title", s => s.note.endsWith("Project map\nBody text"));
  const drawing = "drawings/page-" + owner + ".drawing.json";
  await shot("title");
  await click(ui.drawing);
  await page.keyboard.press("p");
  await drag(ui.penDown, ui.penUp);
  await checkFile("page freehand", s => s.assets[drawing]?.strokes[0]?.points.length >= 2);
  await page.keyboard.press("r");
  await drag([427,305], [645,435]);
  const shapes = s => s.assets[drawing].strokes;
  await checkFile("page rectangle", s => shapes(s)[1]?.shape === "rectangle");
  await click([1118,262]);
  await click([1187,329]);
  await click([1147,328]);
  await click([1127,396]);
  await drag([535,280],[582,287]);
  await checkFile("styled shape", s => {
    const style = shapes(s)[1].style;
    return style?.fill && style.hatch && style.dashed && style.opacity === 0.75 && style.rotation > 0.2;
  });
  await drag([523,359],[573,409]);
  await checkFile("moved shape", s => shapes(s)[1].points[0][0]>0.17);
  await page.keyboard.press("Control+d");
  await checkFile("duplicate shape", s => shapes(s).length===3);
  await page.keyboard.press("Delete");
  await checkFile("removed shape", s => shapes(s).length===2);
  await page.keyboard.press("Control+z");
  const drawn = await checkFile("undo drawing", s => shapes(s).length===3);
  assert.equal(plain.note,drawn.note,"The drawing changed the note body");
  await shot("drawing-saved");
  await page.mouse.move(660,500);
  await page.mouse.wheel(0,855);
  await frames();
  await page.keyboard.press("o");
  await drag([450,300],[600,450]);
  await checkFile("draw after scrolling", s => shapes(s)[3]?.points[0][1] > 0.08);
  await click([1240,82]);
  await page.reload();
  await page.locator("canvas").first().waitFor({ state: "visible" });
  await systemTheme("light");
  await frames();
  await checkFile("page reloaded",s=>shapes(s).length===4);
  await click([500,222]);
  await page.keyboard.type(" edited");
  await checkFile("type through page",s=>s.note.endsWith("Body text edited"));
  await shot("paper");

  const diagram = "drawings/page-" + await create() + ".drawing.json";
  const objects = s => s.assets[diagram]?.strokes || [];
  const label = async (x,y,text) => {
    await page.mouse.dblclick(x,y);
    await frames();
    await page.keyboard.type(text,{delay:20});
    await shot("inline-"+text);
    await page.keyboard.press("Enter");
    await frames();
  };
  await click(ui.drawing);
  await page.keyboard.press("r");
  await click([428,360]);
  assert.equal(objects(await snapshot()).length,0,"Click created an unwanted default rectangle");
  await drag([400,300],[550,400]);
  for(const [x,y,cursor] of [[475,350,"grab"],[550,400,"nwse-resize"]]){
    await page.mouse.move(x,y);
    await waitFor(cursor,async()=>await page.locator("canvas").first().evaluate(c=>getComputedStyle(c).cursor)===cursor);
  }
  await label(475,350,"First");
  await page.keyboard.press("o");
  await drag([780,300],[930,400]);
  await page.keyboard.press("a");
  await drag([480,350],[859,350]);
  await label(665,350,"next");
  const bound = await checkFile("labels and bound arrow",s=>objects(s)[0]?.text==="First" && objects(s)[2]?.text==="next");
  const [box,ellipse,arrow]=objects(bound);
  assert.deepEqual(arrow.bindings,[box.id,ellipse.id]);
  await drag([550,350],[550,320]);
  const pinned=await checkFile("endpoint slides on edge", s=>objects(s)[2].anchors?.[0]?.[1]<0.23);
  const anchor=objects(pinned)[2].anchors[0];
  assert.ok(Math.abs(anchor[0]-1)<0.01 && Math.abs(anchor[1]-0.2)<0.02);
  await page.reload();
  await page.locator("canvas").first().waitFor({state:"visible"});
  await systemTheme("light");
  await frames();
  await click(ui.drawing);
  await drag([475,350],[495,500]);
  await checkFile("attached after reload",s=>objects(s)[2].points[0][1]>0.034);
  await shot("connected");
  assert.deepEqual(objects(await snapshot())[2].anchors[0],anchor);
  await page.keyboard.down("Control");
  await drag([570,470],[560,499]);
  await page.keyboard.up("Control");
  await checkFile("detach with modifier",s=>objects(s)[2].bindings[0]===null);

  const canvas = await insert("canvas");
  const oldCard = (await snapshot()).assets[canvas].cards[0];
  await drag(ui.cardStart, ui.cardEnd);
  const saved = await checkFile("moved card", s => {
    const card = s.assets[canvas].cards.find(c => c.id === oldCard.id);
    return card && Math.abs(card.x - oldCard.x) > 0.05;
  });
  await shot("canvas-saved");
  await page.reload();
  await page.locator("canvas").first().waitFor({ state: "visible" });
  await systemTheme("light");
  assert.deepEqual(await snapshot(), saved, "Reload changed the workspace");
  // A second drag proves that the stored canvas was parsed and mounted again.
  await drag(ui.cardEnd, ui.cardStart);
  await checkFile("reopened card", s => Math.abs(s.assets[canvas].cards[0].x - oldCard.x) < 0.04);
  await shot("reloaded");
  assert.deepEqual(errors, []);
}

async function main() {
  mkdirSync(artifacts, { recursive: true });
  const browser = await chromium.launch({
    channel: process.env.SYNAPBUDDY_BROWSER || "msedge",
    headless: true,
    args: ["--enable-unsafe-swiftshader"],
  });
  try {
    const page = await browser.newPage({ viewport, colorScheme: "light", deviceScaleFactor: 1 });
    try {
      await exercise(page);
      console.log("SynapBuddy browser smoke test passed");
    } catch (error) {
      const screenshot = path.join(artifacts, "integration-failure.png");
      await page.screenshot({ path: screenshot }).catch(() => {});
      console.error("Failure screenshot:", screenshot);
      throw error;
    }
  } finally {
    await browser.close();
  }
}

main().catch(error => {
  console.error(error);
  process.exitCode = 1;
});
