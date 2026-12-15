// Loads knorke_wasm_probe.wasm (plain C ABI, no wasm-bindgen), runs the stealth yard and
// reports checksum and time per tick. Result: window.PROBE (read by run.mjs) and #out.
const hex = (n) => BigInt.asUintN(64, n).toString(16).padStart(16, '0');
const bytes = await (await fetch('knorke_wasm_probe.wasm')).arrayBuffer();
const t0 = performance.now();
const { instance } = await WebAssembly.instantiate(bytes, {});
const compileMs = performance.now() - t0;
const x = instance.exports;

// Browser timers are coarse (0.1 ms): time 200 repetitions at once, best of 5 batches.
const bestMs = (ticks) => {
  let best = Infinity;
  for (let i = 0; i < 5; i++) {
    const s = performance.now();
    for (let j = 0; j < 200; j++) x.knorke_run(ticks);
    best = Math.min(best, (performance.now() - s) / 200);
  }
  return best;
};
const sum = (ticks) => hex(x.knorke_run(ticks));
const out = { userAgent: navigator.userAgent, wasmBytes: bytes.byteLength, compileMs };
out.checksum60 = sum(60);
out.checksum600 = sum(600);
const json = new TextDecoder().decode(new Uint8Array(x.memory.buffer, x.knorke_answer_ptr(), x.knorke_answer_len()));
out.answerTicks = JSON.parse(json).ticks;
bestMs(600); // warm-up
out.baseMs = bestMs(0);
out.run600Ms = bestMs(600);
out.perTickMs = (out.run600Ms - out.baseMs) / 600;
window.PROBE = out;
document.getElementById('out').textContent = JSON.stringify(out, null, 2);
