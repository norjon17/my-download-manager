// Writes app/src-tauri/icons/source.png (1024x1024): rounded square, #6f8dff -> #2fcbe6
// gradient at 140deg, white "download into tray" glyph from the mockups. No dependencies.
// Then: cd app && npx tauri icon src-tauri/icons/source.png
import { writeFileSync } from 'node:fs';
import { deflateSync, crc32 } from 'node:zlib';
import assert from 'node:assert/strict';
import { fileURLToPath } from 'node:url';

const N = 1024, PAD = 64, R = 200; // canvas, margin, corner radius
const S = N - 2 * PAD;
const a = [0x6f, 0x8d, 0xff], b = [0x2f, 0xcb, 0xe6];
// Glyph: the mockup's 24-unit icon (stroke 2.4) at 16/28 of the badge, like the 28px logo.
const U = (S * 16) / 28 / 24, O = N / 2 - 12 * U, HALF = 1.2 * U;
const segs = [[12, 4, 12, 16], [12, 16, 7, 11], [12, 16, 17, 11], [5, 20, 19, 20]]
  .map((s) => s.map((v) => O + v * U));
const ang = (140 * Math.PI) / 180, dx = Math.sin(ang), dy = -Math.cos(ang); // CSS angle

const clamp = (v) => Math.max(0, Math.min(1, v));
function segDist(px, py, [x1, y1, x2, y2]) {
  const vx = x2 - x1, vy = y2 - y1;
  const t = clamp(((px - x1) * vx + (py - y1) * vy) / (vx * vx + vy * vy || 1));
  return Math.hypot(px - x1 - t * vx, py - y1 - t * vy);
}
function rrect(px, py) { // signed distance to the rounded square
  const qx = Math.abs(px - N / 2) - (S / 2 - R), qy = Math.abs(py - N / 2) - (S / 2 - R);
  return Math.hypot(Math.max(qx, 0), Math.max(qy, 0)) + Math.min(Math.max(qx, qy), 0) - R;
}

const px = Buffer.alloc(N * (N * 4 + 1));
const L = Math.abs(S * dx) + Math.abs(S * dy);
for (let y = 0; y < N; y++) {
  const row = y * (N * 4 + 1); // filter byte 0 already
  for (let x = 0; x < N; x++) {
    const cx = x + 0.5, cy = y + 0.5;
    const shape = clamp(0.5 - rrect(cx, cy));
    const t = clamp(((cx - N / 2) * dx + (cy - N / 2) * dy) / L + 0.5);
    const glyph = clamp(HALF + 0.5 - Math.min(...segs.map((s) => segDist(cx, cy, s))));
    const i = row + 1 + x * 4;
    for (let c = 0; c < 3; c++) px[i + c] = Math.round((a[c] + (b[c] - a[c]) * t) * (1 - glyph) + 255 * glyph);
    px[i + 3] = Math.round(255 * shape);
  }
}

// Self-check: corners transparent, glyph shaft white, background is gradient.
const at = (x, y) => [...px.subarray(y * (N * 4 + 1) + 1 + x * 4, y * (N * 4 + 1) + 5 + x * 4)];
assert.equal(at(0, 0)[3], 0);
assert.deepEqual(at(512, Math.round(O + 10 * U)), [255, 255, 255, 255]);
assert.equal(at(PAD + 120, PAD + 120)[3], 255);
assert.notDeepEqual(at(PAD + 120, PAD + 120), at(N - PAD - 120, N - PAD - 120));

const chunk = (type, data) => {
  const body = Buffer.concat([Buffer.from(type), data]);
  const out = Buffer.alloc(body.length + 8);
  out.writeUInt32BE(data.length, 0);
  body.copy(out, 4);
  out.writeUInt32BE(crc32(body), body.length + 4);
  return out;
};
const ihdr = Buffer.alloc(13);
ihdr.writeUInt32BE(N, 0); ihdr.writeUInt32BE(N, 4);
ihdr[8] = 8; ihdr[9] = 6; // 8-bit RGBA
const out = fileURLToPath(new URL('../app/src-tauri/icons/source.png', import.meta.url));
writeFileSync(out, Buffer.concat([
  Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
  chunk('IHDR', ihdr), chunk('IDAT', deflateSync(px, { level: 9 })), chunk('IEND', Buffer.alloc(0)),
]));
console.log('wrote', out);
