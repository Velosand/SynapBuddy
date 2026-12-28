"use strict";

// Run with the Playwright dependency from web/tests/README.md. Exercise the
// checkpoint bridge independently of WebGPU, the server and authentication.
const assert = require("node:assert/strict");
const path = require("node:path");
const { chromium } = require(require.resolve("playwright-core", {
  paths: [path.resolve(__dirname, "../../target/smoke"), __dirname],
}));

async function main() {
  const browser = await chromium.launch({
    channel: process.env.SYNAPBUDDY_BROWSER || "msedge",
    headless: true,
  });
  try {
    const page = await browser.newPage();
    const key = "synapbuddy.sync.v1/test";
    const errors = [];
    page.on("pageerror", error => errors.push(error.message));
    await page.route("**/*", route => {
      const url = new URL(route.request().url());
      if (url.pathname === "/") {
        return route.fulfill({ path: path.resolve(__dirname, "../index.html") });
      }
      if (url.pathname === "/synapbuddy.js") {
        return route.fulfill({ contentType: "text/javascript", body: "export default function init() {}" });
      }
      return route.abort();
    });
    async function ready() {
      await page.waitForSelector("#startup", { state: "detached" });
    }
    const read = () => page.evaluate(k => window.synapbuddyReadCheckpoint(k), key);
    await page.goto("http://127.0.0.1:8080/");
    await ready();
    assert.equal(await read(), null);
    const journal = await page.evaluate(k => {
      window.synapbuddyWriteCheckpoint(k, "AA==");
      window.synapbuddyWriteCheckpoint(k, "AQ==");
      return localStorage.getItem(k);
    }, key);
    assert.equal(journal, "AQ==");
    await page.waitForFunction(k => localStorage.getItem(k) === "@indexeddb-v1", key);
    await page.reload();
    await ready();
    assert.equal(await read(), "AQ==");
    // Simulate process death after the journal write but before IDB completes.
    await page.evaluate(k => localStorage.setItem(k, "Ag=="), key);
    await page.reload();
    await ready();
    assert.equal(await read(), "Ag==");
    await page.addInitScript(() => Object.defineProperty(window, "indexedDB", { value: undefined }));
    await page.reload();
    await ready();
    await page.evaluate(k => window.synapbuddyWriteCheckpoint(k, "Aw=="), key);
    await page.reload();
    await ready();
    assert.equal(await read(), "Aw==");
    await page.evaluate(k => localStorage.setItem(k, "@indexeddb-v1"), key);
    await assert.rejects(read, /Missing IndexedDB checkpoint/);
    assert.deepEqual(errors, []);
    console.log("IndexedDB checkpoint and recovery checks passed");
  } finally {
    await browser.close();
  }
}

main().catch(error => {
  console.error(error);
  process.exitCode = 1;
});
