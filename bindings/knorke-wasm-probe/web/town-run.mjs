// Headless Chromium runs the town scenario(s): `PW_DIR=<dir with playwright-core> [CHROME=<exe>] node town-run.mjs 500 1000 ...`
// (after `cargo build -p knorke-wasm-probe --release --target wasm32-unknown-unknown`). Env DAYS (default 2).
import { createServer } from 'node:http';
import { readFile } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { dirname, join, extname } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const wasm = join(here, '../../../target/wasm32-unknown-unknown/release/knorke_wasm_probe.wasm');
const { chromium } = createRequire(join(process.env.PW_DIR ?? here, 'x.js'))('playwright-core');
const types = { '.html': 'text/html', '.js': 'text/javascript' };
const server = createServer(async (req, res) => {
  const name = req.url.split('?')[0].replace(/^\/$/, '/town.html').slice(1);
  if (name === 'knorke_wasm_probe.wasm') res.writeHead(200, { 'content-type': 'application/wasm' }).end(await readFile(wasm));
  else if (['town.html', 'town.js'].includes(name)) res.writeHead(200, { 'content-type': types[extname(name)] }).end(await readFile(join(here, name)));
  else res.writeHead(404).end();
}).listen(0, '127.0.0.1');
await new Promise((r) => server.once('listening', r));
const browser = await chromium.launch({ headless: true, executablePath: process.env.CHROME });
for (const n of process.argv.slice(2).length ? process.argv.slice(2) : ['500']) {
  const page = await browser.newPage();
  page.on('pageerror', (e) => console.error('pageerror', e));
  await page.goto(`http://127.0.0.1:${server.address().port}/?n=${n}&bench=${process.env.DAYS ?? 2}`);
  await page.waitForFunction('window.TOWN', null, { timeout: 600000 });
  console.log(JSON.stringify(await page.evaluate('window.TOWN')));
  await page.close();
}
await browser.close();
server.close();
