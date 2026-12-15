// The town in the browser: Rust/WASM simulation, canvas squares. Query: ?n=500 (residents),
// ?bench=days (headless scenario: scripted roadblock, result in window.TOWN, used by town-run.mjs).
const q = new URLSearchParams(location.search);
const n = +(q.get('n') ?? 500);
const { instance } = await WebAssembly.instantiate(await (await fetch('knorke_wasm_probe.wasm')).arrayBuffer(), {});
const x = instance.exports;
const hex = (v) => BigInt.asUintN(64, v).toString(16).padStart(16, '0');
const bytes = (len) => new Uint8Array(x.memory.buffer, x.knorke_town_buf(), len).slice();
const SIDE = 64, S = 10;

if (q.has('bench')) {
  const ticks = +q.get('bench') * 1440, step = 10;
  x.knorke_town_new(n, 1);
  let total = 0, max = 0;
  for (let t = 0; t < ticks; t += step) { // timers are coarse: time batches of 10 ticks
    const s = performance.now();
    x.knorke_town_tick(step);
    const ms = (performance.now() - s) / step;
    total += ms * step;
    max = Math.max(max, ms);
  }
  window.TOWN = { n, ticks, checksum: hex(x.knorke_town_checksum()), avgMs: total / ticks, maxBatchAvgMs: max };
} else {
  x.knorke_town_new(n, 0);
  const map = bytes(x.knorke_town_map());
  const ctx = document.getElementById('c').getContext('2d');
  const tile = ['#888', '#333', '#7a5', '#58c', '#c83', '#d22'];
  const person = ['#fff', '#0ff', '#fd0', '#f0f', '#f00'];
  let speed = 1, paused = false, tickMs = 0;
  const draw = () => {
    for (let i = 0; i < map.length; i++) {
      ctx.fillStyle = tile[map[i]];
      ctx.fillRect((i % SIDE) * S, Math.floor(i / SIDE) * S, S, S);
    }
    const r = bytes(x.knorke_town_render());
    for (let i = 0; i < r.length; i += 3) {
      ctx.fillStyle = person[r[i + 2]];
      ctx.fillRect(r[i] * S + 3, r[i + 1] * S + 3, 4, 4);
    }
    const t = x.knorke_town_stat(5), m = t % 1440;
    document.getElementById('hud').textContent =
      `day ${1 + Math.floor(t / 1440)} ${String(Math.floor(m / 60)).padStart(2, '0')}:${String(m % 60).padStart(2, '0')}` +
      `  home ${x.knorke_town_stat(0)} work ${x.knorke_town_stat(1)} tavern ${x.knorke_town_stat(2)}` +
      `  walking ${x.knorke_town_stat(3)} stuck ${x.knorke_town_stat(4)}  ${tickMs.toFixed(3)} ms/tick  x${speed}`;
  };
  const frame = () => {
    if (!paused) {
      const s = performance.now();
      x.knorke_town_tick(speed);
      tickMs = (performance.now() - s) / speed;
    }
    draw();
    requestAnimationFrame(frame);
  };
  const canvas = document.getElementById('c');
  canvas.onclick = (e) => {
    const r = canvas.getBoundingClientRect();
    x.knorke_town_toggle(Math.floor((e.clientX - r.left) * 640 / r.width / S), Math.floor((e.clientY - r.top) * 640 / r.height / S));
    map.set(bytes(x.knorke_town_map()));
  };
  onkeydown = (e) => {
    if (e.key === ' ') paused = !paused;
    if (e.key === 'ArrowUp') speed = Math.min(60, speed * 2);
    if (e.key === 'ArrowDown') speed = Math.max(1, speed >> 1);
  };
  frame();
  window.TOWN_UI = { click: (cx, cy) => canvas.onclick({ clientX: cx * S + S / 2 + canvas.getBoundingClientRect().left, clientY: cy * S + S / 2 + canvas.getBoundingClientRect().top }) };
}
