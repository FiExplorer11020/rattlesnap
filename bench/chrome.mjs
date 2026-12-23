// The least a browser can do: launch Chromium, draw a local page with the same look, take a screenshot.
// No network, no website: this separates the cost of the browser from the cost of carbon.now.sh.
import { chromium } from "playwright";
import hljs from "highlight.js";
import { readFileSync } from "node:fs";
const [, , file, out] = process.argv;
const code = hljs.highlightAuto(readFileSync(file, "utf8")).value;
const browser = await chromium.launch();
const page = await browser.newPage({ deviceScaleFactor: 2 });
await page.setContent(`<style>body{margin:0;display:inline-block}#a{padding:56px;background:linear-gradient(135deg,#ff5f8f,#a65bf0,#4f7bff)}
pre{margin:0;padding:22px;border-radius:11px;background:#16141f;color:#e8e6f2;font:15px/21px monospace;box-shadow:0 14px 36px #0007}</style><div id=a><pre>${code}</pre></div>`);
await page.locator("#a").screenshot({ path: out });
await browser.close();
