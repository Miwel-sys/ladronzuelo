// Hace la letra de los títulos: src/fonts/ladronzuelo.otf
//   npm run letra
//
// Cada letra es el recorrido de un rotulador de punta ancha. Se pinta sobre una rejilla de
// 24 px por eme y cada píxel pasa a ser un cuadrado de la fuente, así que a 24 px o a un
// múltiplo cae entera en la pantalla. Las minúsculas son mayúsculas más bajas.
import fs from 'node:fs';
import { fileURLToPath } from 'node:url';
import opentype from 'opentype.js';

const { Font, Glyph, Path } = opentype;
const EM = 24;
const PX = 100;
const TALL = 13;

/** Ancho y trazos, con la y hacia abajo y la línea base en 13. */
const STROKES = {
  0: [8, '5,0.2 1.2,3.4 1,9.4 4,12.8 7.4,9.6 7.4,3.6 3.6,-0.2'],
  1: [4, '-0.4,3.4 3,0 2.8,13.4'],
  2: [7.4, '0.2,3 4,0.2 7,3 6,6.4 0.6,12.8 7.8,12'],
  3: [7.4, '0.2,1 7,0.6 3.2,5.6 7,8 6.4,11.4 0,12.8'],
  4: [8, '5.8,13.6 5.8,0 0,9 8.4,8.4'],
  5: [7.4, '7.4,0.4 1.4,1 1.2,6 6.4,7 7,10.4 3.4,12.8 0,11.6'],
  6: [7.6, '6.8,0.6 2,4 1,9.6 4,12.8 7.2,10 5.6,7 1.4,8'],
  7: [7.4, '0,0.9 7.6,0.3 2.8,13.6'],
  8: [7.6, '4.4,6 1.4,3.4 4,0.2 6.8,3 1,9.8 4,12.8 7.2,10 3.6,5.6'],
  9: [7.6, '6.8,5 3.6,6.6 1.2,3.4 4,0.2 7,3 6,13.4'],
  A: [9, '0,13.4 4.6,0 9,13.6 | -0.6,9.4 8.6,8'],
  B: [8, '1,-0.3 1,13.3 | -0.4,0.6 6.6,2 6.6,4.6 2,6.4 7.8,8.6 7.2,11.4 0,13'],
  C: [8, '8,2.6 5,0.2 1.2,3.4 0.8,9.4 4,12.8 8.2,10.8'],
  D: [8.6, '1.4,-0.6 1.2,13 | -0.8,0.8 5.6,1.4 8.4,5.6 7.2,10 0,13'],
  E: [7.4, '1.2,0.4 1,12.8 | 0.6,0.8 7.6,0 | 1,6.8 6,6 | 0.6,13 8,12'],
  F: [7.2, '1.2,0.4 1,13.8 | 0.4,0.8 7.8,0 | 1,6.8 6,6'],
  G: [8.6, '8,2.4 5,0.2 1.2,3.4 0.8,9.4 4,12.8 8,11 8,7.2 4.6,7.4'],
  H: [8.6, '1.2,-0.2 1,13.2 | 8,-0.6 7.8,13.8 | -0.4,7.4 8.6,6'],
  I: [2, '1.2,-0.2 1,13.4'],
  J: [7, '5.8,0.2 5.6,10 3.2,12.8 -0.4,10.2 | 2.6,0.6 8,0'],
  K: [8, '1.2,-0.4 1,13.4 | 8,-0.2 1.6,7.4 8.6,13.8'],
  L: [6.8, '1.2,-0.4 1,12.8 7.4,12'],
  M: [11, '0.6,13.4 1.6,0.2 5.6,8.4 9.6,-0.2 10.4,13.8'],
  N: [8.8, '1,13.4 1.2,0.2 7.8,12.8 8,-0.8'],
  O: [8.8, '5.4,0.2 1.4,3.2 1,9.4 4.4,12.8 8.2,9.6 8.2,3.6 3.8,-0.2'],
  P: [7.6, '1.2,-0.2 1,13.8 | -0.4,0.8 6.8,1.8 7.2,5 1,8'],
  Q: [9, '5.4,0.2 1.4,3.2 1,9.4 4.4,12.8 8.2,9.6 8.2,3.6 3.8,-0.2 | 5,8.6 9.8,14.8'],
  R: [8, '1.2,-0.2 1,13.4 | -0.4,0.8 6.6,1.8 7,4.8 1.2,7.6 8.4,13.8'],
  S: [7.8, '7.8,2 4.4,0.2 1,2.8 1.6,5.2 6.8,7.8 7.4,10.4 3.8,12.8 -0.2,11'],
  T: [8, '-0.4,0.9 8.4,0 | 4.2,0.6 3.8,13.8'],
  U: [8.4, '1.2,-0.4 1,10 4,12.8 7.6,10 7.8,-0.6'],
  V: [8.6, '0,-0.2 4.4,12.8 8.8,-0.8'],
  W: [12, '0,-0.2 2.8,12.6 6,4 9,12.8 12,-0.8'],
  X: [8.2, '0,-0.2 8.2,13.2 | 8.2,-0.6 0,13.8'],
  Y: [8.4, '0,-0.2 4.4,6.8 | 8.6,-0.8 4.2,7 3.6,13.8'],
  Z: [8, '0,0.9 7.8,0.2 0.6,12.6 8.6,12'],
  '?': [7, '0.2,2.6 3.6,0.2 6.8,3 3.6,6.6 3.4,9 | 3.2,12 3.4,13'],
  '!': [2.4, '1.4,-0.4 1.2,8.8 | 1,12 1.2,13'],
  '.': [2.4, '1,12 1.2,13'],
  ',': [2.4, '1.4,12 0.4,15'],
  ':': [2.4, '1.2,5 1.4,6 | 1,12 1.2,13'],
  '-': [5, '0.2,7.4 5,6.8'],
};
/** Las que abren son las que cierran, giradas. */
for (const [open, shut] of [['¿', '?'], ['¡', '!']]) {
  const [w, path] = STROKES[shut];
  STROKES[open] = [w, path.replace(/([-\d.]+),([-\d.]+)/g, (_, x, y) => `${(w - x).toFixed(1)},${(15.5 - y).toFixed(1)}`)];
}

const CHARS = 'ABCDEFGHIJKLMNÑOPQRSTUVWXYZabcdefghijklmnñopqrstuvwxyzáéíóúüÁÉÍÓÚÜ0123456789¿?¡!.,:- ';
/**
 * Nadie escribe dos veces igual la misma letra. En estos grupos, la que lleva un número
 * detrás sale de otra pasada; van como ligaduras, así que el texto sigue siendo el que es.
 */
const TWICE = ['l1l', 'ga1s1', 'ga1r1', 'e1nl', 'l1ac1e', 'te1s1', 'i1al', 'ha1n1', 'e1st', 'va1c', 'o1s', 'e1nt', 'e1mb', 'c1i1ó', 't1t', 'e1e', 'c1c', 'p1p', 'o1wnlo', 't1it'];

/** Azar que siempre sale igual. */
const hash = (a, b) => {
  const s = Math.sin(a * 127.1 + b * 311.7) * 43758.5453;
  return s - Math.floor(s);
};

/** Pinta una letra. La `pass` 0 es la de siempre; las demás tiemblan distinto. */
export function draw(ch, pass = 0) {
  if (ch === ' ') return { px: new Set(), adv: 6 };
  const id = CHARS.indexOf(ch) + 1;
  const [base, mark] = ch.normalize('NFD');
  const small = base !== base.toUpperCase();
  const [width, path] = STROKES[base.toUpperCase()];
  const capital = /[A-Z]/.test(base);
  const sx = capital ? 0.98 : 0.88;
  const sy = capital ? 16.5 / TALL : 0.96;
  const hop = small ? [0, -0.7, 0.5, 0, 0.8, -0.4][(id + pass * 2) % 6] : 0;
  const lean = [0.05, -0.03, 0.09, 0.02][(id + pass) % 4];
  const shake = (n) => (pass ? (hash(id + n, pass) - 0.5) * 1.3 : 0);
  let n = 0;
  const strokes = path.split(' | ').map((stroke) =>
    stroke.split(' ').map((point) => {
      const [x, y] = point.split(',').map(Number);
      return [x * sx - (y - TALL) * lean + shake(n++), (y - TALL) * sy + hop + shake(n++)];
    }),
  );
  const w = width * sx;
  const top = -TALL * sy;
  if (mark === '\u0301') strokes.push([[w * 0.45, top - 2.2], [w * 0.45 + 3, top - 4.4]]);
  if (mark === '\u0303') strokes.push([[w * 0.1, top - 2.4], [w * 0.4, top - 3.8], [w * 0.6, top - 2.4], [w * 0.95, top - 3.8]]);
  if (mark === '\u0308') strokes.push([[w * 0.22, top - 3], [w * 0.24, top - 2.6]], [[w * 0.78, top - 3.4], [w * 0.8, top - 3]]);

  const px = new Set();
  strokes.forEach((points, s) => {
    const long = points.slice(1).map((p, i) => Math.hypot(p[0] - points[i][0], p[1] - points[i][1]));
    const all = long.reduce((a, b) => a + b, 0);
    let gone = 0;
    points.slice(1).forEach((to, i) => {
      const from = points[i];
      const steps = Math.ceil(Math.max(25, long[i] * 4));
      for (let k = 0; k <= steps; k++) {
        const t = k / steps;
        const d = (gone + t * long[i]) / all;
        // El pulso, y la presión: entra suave y se levanta al acabar.
        const x = from[0] + (to[0] - from[0]) * t + Math.sin(d * 7 + id * 1.7 + s + pass * 2) * 0.28;
        const y = from[1] + (to[1] - from[1]) * t;
        const press = (all < 3 ? 0.75 : 1) * (d > 0.9 ? 1 - (d - 0.9) * 4 : d < 0.05 ? 0.85 : 1);
        for (let q = -1; q <= 1; q += 0.2) px.add(`${Math.floor(x + q * 1.25 * press + 0.9)},${-Math.floor(y - q * 0.95 * press) - 1}`);
      }
      gone += long[i];
    });
  });
  return { px, adv: Math.ceil(w + 3.5) };
}

/** De píxeles a contorno: tiras horizontales, juntas las que coinciden con la de abajo. */
function outline(px) {
  const rows = Map.groupBy([...px].map((p) => p.split(',').map(Number)), ([, y]) => y);
  const boxes = [];
  for (const y of [...rows.keys()].sort((a, b) => a - b)) {
    const xs = rows.get(y).map(([x]) => x).sort((a, b) => a - b);
    xs.forEach((x, i) => {
      if (xs[i - 1] === x - 1) return;
      let end = i;
      while (xs[end + 1] === xs[end] + 1) end++;
      const below = boxes.find((b) => b[0] === x && b[1] === xs[end] + 1 && b[3] === y);
      if (below) below[3] = y + 1;
      else boxes.push([x, xs[end] + 1, y, y + 1]);
    });
  }
  const path = new Path();
  for (const [l, r, b, t] of boxes.map((box) => box.map((v) => v * PX))) {
    path.moveTo(l, b);
    path.lineTo(l, t);
    path.lineTo(r, t);
    path.lineTo(r, b);
    path.close();
  }
  return path;
}

function build() {
  const glyph = (name, { px, adv }, unicode) => new Glyph({ name, unicode, advanceWidth: adv * PX, path: outline(px) });
  const glyphs = [new Glyph({ name: '.notdef', advanceWidth: 8 * PX, path: new Path() })];
  const index = {};
  for (const ch of CHARS) {
    const code = ch.codePointAt(0);
    index[ch] = glyphs.push(glyph(`uni${code.toString(16).toUpperCase().padStart(4, '0')}`, draw(ch), code)) - 1;
  }
  const groups = TWICE.map((spec) => {
    const letters = [...spec.matchAll(/(\D)(\d?)/g)].map(([, ch, pass]) => ({ ch, pass: +pass }));
    const all = { px: new Set(), adv: 0 };
    for (const { ch, pass } of letters) {
      const one = draw(ch, pass);
      for (const p of one.px) {
        const [x, y] = p.split(',').map(Number);
        all.px.add(`${x + all.adv},${y}`);
      }
      all.adv += one.adv;
    }
    const text = letters.map((l) => l.ch).join('');
    return { sub: letters.map((l) => index[l.ch]), by: glyphs.push(glyph(`grupo_${text.normalize('NFD').replace(/[^a-z]/g, '')}`, all)) - 1 };
  });

  const font = new Font({ familyName: 'Ladronzuelo', styleName: 'Regular', unitsPerEm: EM * PX, ascender: 19 * PX, descender: -5 * PX, glyphs });
  for (const g of groups) for (const script of ['DFLT', 'latn']) font.substitution.add('liga', g, script);
  fs.writeFileSync(new URL('../src/fonts/ladronzuelo.otf', import.meta.url), Buffer.from(font.toArrayBuffer()));
}
if (process.argv[1] === fileURLToPath(import.meta.url)) build();
