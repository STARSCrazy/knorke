// Takes the `EXT_meshopt_compression` off GLB files, which `pack_motions.py` cannot read.
//   node unpack.mjs <meshoptimizer's meshopt_decoder.mjs> <folder> <new folder>
import fs from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';

const [decoder, from, to] = process.argv.slice(2);
const { MeshoptDecoder } = await import(pathToFileURL(path.resolve(decoder)));
await MeshoptDecoder.ready;
fs.mkdirSync(to, { recursive: true });
for (const name of fs.readdirSync(from).filter((n) => n.endsWith('.glb'))) {
  const file = fs.readFileSync(path.join(from, name)), size = file.readUInt32LE(12);
  const doc = JSON.parse(file.subarray(20, 20 + size)), packed = file.subarray(28 + size), parts = [];
  let at = 0;
  for (const view of doc.bufferViews) {
    const m = view.extensions?.EXT_meshopt_compression;
    const part = m ? Buffer.alloc(m.count * m.byteStride) : packed.subarray(view.byteOffset ?? 0, (view.byteOffset ?? 0) + view.byteLength);
    if (m) MeshoptDecoder.decodeGltfBuffer(part, m.count, m.byteStride, packed.subarray(m.byteOffset ?? 0, (m.byteOffset ?? 0) + m.byteLength), m.mode, m.filter);
    const fill = Buffer.alloc(-part.length & 3);
    delete view.extensions;
    Object.assign(view, { buffer: 0, byteOffset: at, byteLength: part.length });
    parts.push(part, fill);
    at += part.length + fill.length;
  }
  delete doc.extensionsUsed;
  delete doc.extensionsRequired;
  doc.buffers = [{ byteLength: at }];
  let text = JSON.stringify(doc);
  text += ' '.repeat(-Buffer.byteLength(text) & 3);
  const head = Buffer.alloc(20), chunk = Buffer.alloc(8), length = Buffer.byteLength(text);
  [0x46546c67, 2, 28 + length + at, length, 0x4e4f534a].forEach((x, i) => head.writeUInt32LE(x, 4 * i));
  chunk.writeUInt32LE(at, 0);
  chunk.writeUInt32LE(0x004e4942, 4);
  fs.writeFileSync(path.join(to, name), Buffer.concat([head, Buffer.from(text), chunk, ...parts]));
}
