// Serves web/ + the wasm file on a free local port and runs index.html in headless Chromium.
//   cargo build -p knorke-wasm-probe --release --target wasm32-unknown-unknown
//   PW_DIR=<dir with `npm i playwright-core`> [CHROME=<chrome.exe>] node run.mjs
// Without CHROME, Playwright's own Chromium is used (`npx playwright install chromium`).
import { createServer } from 'node:http';
import { readFile } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const wasm = join(here, '../../../target/wasm32-unknown-unknown/release/knorke_wasm_probe.wasm');
const { chromium } = createRequire(join(process.env.PW_DIR ?? here, 'x.js'))('playwright-core');
const files = { '/': ['index.html', 'text/html'], '/probe.js': ['probe.js', 'text/javascript'] };
const server = createServer(async (req, res) => {
  const url = req.url === '/index.html' ? '/' : req.url;
  if (url === '/knorke_wasm_probe.wasm') {
    res.writeHead(200, { 'content-type': 'application/wasm' }).end(await readFile(wasm));
  } else if (files[url]) {
    res.writeHead(200, { 'content-type': files[url][1] }).end(await readFile(join(here, files[url][0])));
  } else res.writeHead(404).end();
}).listen(0, '127.0.0.1');
await new Promise((r) => server.once('listening', r));
const browser = await chromium.launch({ headless: true, executablePath: process.env.CHROME });
const page = await browser.newPage();
page.on('pageerror', (e) => console.error('pageerror', e));
await page.goto(`http://127.0.0.1:${server.address().port}/`);
await page.waitForFunction('window.PROBE', null, { timeout: 60000 });
console.log(JSON.stringify(await page.evaluate('window.PROBE'), null, 2), '\nbrowser', browser.version());
await browser.close();
server.close();
