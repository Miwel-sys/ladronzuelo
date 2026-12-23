// Pinta los iconos y las imágenes del instalador con el mismo dibujo que sale en la ventana.
//   npm run icono
import fs from 'node:fs';
import zlib from 'node:zlib';
import { THIEF, crack, palette, plaster, tally, thief, wall } from '../src/pixel.ts';

const OUT = new URL('../src-tauri/icons/', import.meta.url);
const INK = palette({ h: 72, c: 0.115, l: 0.72 }, true);
const VIVID = 6;

/** Esquinas mordidas, a escalones. */
const corner = (n) => (n >= 64 ? [9, 6, 4, 3, 2, 2, 1, 1, 1] : n >= 24 ? [3, 2, 1] : [2, 1]);
function cut(px, n) {
  corner(n).forEach((k, y) => {
    for (let x = 0; x < k; x++) for (const [a, b] of [[x, y], [n - 1 - x, y], [x, n - 1 - y], [n - 1 - x, n - 1 - y]]) px[b * n + a] = 0;
  });
  return { n, px };
}

/** De 64 en adelante: él, con la capucha y su media sonrisa. */
function portrait() {
  const n = 64;
  const body = thief({ x: 22, y: -16, z: 52, k: 1.45 }, { mood: 'sly', x: 0.25, y: 0.2, shut: 0 });
  const left = (THIEF.w - n) / 2;
  const top = 4;
  const px = new Uint32Array(n * n);
  for (let y = 0; y < n; y++) {
    for (let x = 0; x < n; x++) {
      const t = body[(y + top) * THIEF.w + x + left];
      px[y * n + x] = INK[t >= 0 ? t : VIVID];
    }
  }
  return cut(px, n);
}

/** Por debajo no caben los detalles: capucha, pasamontañas y dos ojos. */
const EYES = {
  16: { y: 7, x: 4, rows: ['55..', '5005', '.555'] },
  20: { y: 8, x: 5, rows: ['55...', '5555.', '55005', '.5005'] },
  24: { y: 10, x: 6, rows: ['55....', '5555..', '555005', '.55005', '..555.'] },
};
function glyph(n) {
  const px = new Uint32Array(n * n);
  const c = (n - 1) / 2;
  const at = (x, y, cy, rx, ry) => ((x - c) / (rx * n)) ** 2 + ((y - cy * n) / (ry * n)) ** 2;
  for (let y = 0; y < n; y++) {
    for (let x = 0; x < n; x++) {
      const tip = y < n * 0.4 && y > n * 0.05 && Math.abs(x - n * 0.6) < (y - n * 0.02) * 0.62;
      const hood = at(x, y, 0.56, 0.4, 0.42) < 1 || tip || (y > n * 0.8 && Math.abs(x - c) < n * 0.4);
      const face = at(x, y, 0.57, 0.29, 0.31) < 1;
      px[y * n + x] = INK[face ? 0 : hood ? (x - c + (y - n * 0.5) * 0.7 < -n * 0.12 ? 5 : 3) : VIVID];
    }
  }
  const e = EYES[n];
  e.rows.forEach((row, j) =>
    [...row].forEach((t, i) => {
      if (t === '.') return;
      // El derecho es el izquierdo del revés.
      px[(e.y + j) * n + e.x + i - 1] = INK[+t];
      px[(e.y + j) * n + (n - 1 - (e.x + i - 1))] = INK[+t];
    }),
  );
  return cut(px, n);
}

function png({ n, px }, size) {
  const k = size / n;
  const raw = Buffer.alloc(size * (size * 4 + 1));
  for (let y = 0, at = 0; y < size; y++) {
    raw[at++] = 0;
    for (let x = 0; x < size; x++, at += 4) raw.writeUInt32LE(px[Math.floor(y / k) * n + Math.floor(x / k)], at);
  }
  const chunk = (name, data) => {
    const body = Buffer.concat([Buffer.from(name), data]);
    const out = Buffer.alloc(body.length + 8);
    out.writeUInt32BE(data.length);
    body.copy(out, 4);
    out.writeUInt32BE(zlib.crc32(body), body.length + 4);
    return out;
  };
  const head = Buffer.alloc(13);
  head.writeUInt32BE(size, 0);
  head.writeUInt32BE(size, 4);
  head.set([8, 6, 0, 0, 0], 8);
  return Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), chunk('IHDR', head), chunk('IDAT', zlib.deflateSync(raw, { level: 9 })), chunk('IEND', Buffer.alloc(0))]);
}

const big = portrait();
const small = { 16: glyph(16), 20: glyph(20), 24: glyph(24) };
const at = (size) => png(size >= 64 ? big : small[size % 24 === 0 ? 24 : size % 20 === 0 ? 20 : 16], size);
const save = (name, data) => fs.writeFileSync(new URL(name, OUT), data);

save('32x32.png', at(32));
save('ventana.png', at(64));
save('128x128.png', at(128));
save('128x128@2x.png', at(256));
save('icon.png', at(512));

// Tauri usa la primera capa del .ico para la ventana.
const layers = [48, 16, 20, 24, 32, 40, 64, 128, 256].map((size) => ({ size, data: at(size) }));
const dir = Buffer.alloc(6 + 16 * layers.length);
dir.writeUInt16LE(1, 2);
dir.writeUInt16LE(layers.length, 4);
let offset = dir.length;
layers.forEach(({ size, data }, i) => {
  const o = 6 + 16 * i;
  dir[o] = dir[o + 1] = size % 256;
  dir.writeUInt16LE(1, o + 4);
  dir.writeUInt16LE(32, o + 6);
  dir.writeUInt32LE(data.length, o + 8);
  dir.writeUInt32LE(offset, o + 12);
  offset += data.length;
});
save('icon.ico', Buffer.concat([dir, ...layers.map((l) => l.data)]));

/** Él contra la pared, en un lienzo de w x h. `top` es dónde cae la punta de la capucha. */
function mural(w, h, top, chalk) {
  const left = Math.round((w - THIEF.w) / 2);
  const n = wall(w, h, w / 2, top + 44, 50);
  crack(n, w, h, w * 0.8, -2, 50, -0.3, 7);
  const plane = Int8Array.from(n, (v, i) => plaster(v, i % w, Math.floor(i / w)));
  tally(plane, w, h, chalk.length * 5, chalk);
  const body = thief({ x: 26, y: -14, z: 52, k: 1.3 }, { mood: 'sly', x: 0.35, y: 0.2, shut: 0 });
  for (let y = 0; y < h; y++) {
    for (let x = 0; x < w; x++) {
      const [bx, by] = [x - left, y - top];
      const t = bx >= 0 && bx < THIEF.w && by >= 0 && by < THIEF.ledge ? body[by * THIEF.w + bx] : -1;
      if (t >= 0) plane[y * w + x] = t;
    }
  }
  return Uint32Array.from(plane, (t) => INK[t]);
}

/** El instalador solo entiende BMP de 24 bits, que va de abajo arriba. */
function bmp(px, n, w, h, k) {
  const row = Math.ceil((w * 3) / 4) * 4;
  const out = Buffer.alloc(54 + row * h);
  out.write('BM');
  out.writeUInt32LE(out.length, 2);
  out.writeUInt32LE(54, 10);
  out.writeUInt32LE(40, 14);
  out.writeInt32LE(w, 18);
  out.writeInt32LE(h, 22);
  out.writeUInt16LE(1, 26);
  out.writeUInt16LE(24, 28);
  out.writeUInt32LE(row * h, 34);
  for (let y = 0; y < h; y++) {
    for (let x = 0; x < w; x++) {
      const c = px[Math.floor(y / k) * n + Math.floor(x / k)];
      out.set([(c >> 16) & 255, (c >> 8) & 255, c & 255], 54 + (h - 1 - y) * row + x * 3);
    }
  }
  return out;
}
save('instalador-lado.bmp', bmp(mural(82, 157, 157 - THIEF.ledge, [[10, 40], [34, 38], [58, 41]]), 82, 164, 314, 2));
save('instalador-cabecera.bmp', bmp(mural(75, 29, -24, []), 75, 150, 57, 2));
if (process.argv[2]) for (const l of layers) fs.writeFileSync(`${process.argv[2]}/i${l.size}.png`, l.data);
