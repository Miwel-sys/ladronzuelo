/**
 * Un código QR, sin nada de fuera. Siempre del mismo tamaño: 33 por 33 (versión 4) con
 * corrección M, donde caben 62 letras. La dirección que se enseña al móvil nunca pasa de 54.
 */
export const QR = 33;
/** Dos bloques de 32 bytes, cada uno con 18 de corrección. */
const BLOCK = 32;
const SPARE = 18;

// Cuentas en GF(256), que es donde vive la corrección de errores.
const EXP: number[] = [];
const LOG: number[] = [];
for (let i = 0, x = 1; i < 255; i++) {
  EXP[i] = EXP[i + 255] = x;
  LOG[x] = i;
  x = (x << 1) ^ (x > 127 ? 0x11d : 0);
}
const times = (a: number, b: number) => (a && b ? EXP[LOG[a] + LOG[b]] : 0);

/** Lo que se añade a un bloque para poder leerlo aunque falte un trozo. */
function spare(block: number[]): number[] {
  let factor = [1];
  for (let i = 0; i < SPARE; i++) factor = [...factor, 0].map((v, k) => v ^ times(factor[k - 1] ?? 0, EXP[i]));
  const rest = [...block, ...Array<number>(SPARE).fill(0)];
  for (let i = 0; i < block.length; i++) {
    const lead = rest[i];
    factor.forEach((f, k) => (rest[i + k] ^= times(f, lead)));
  }
  return rest.slice(block.length);
}

function bits(text: string): number[] {
  const bytes = [...new TextEncoder().encode(text)];
  if (bytes.length > 2 * BLOCK - 2) throw new Error('No cabe en el QR');
  const split = (v: number, n: number) => Array.from({ length: n }, (_, i) => (v >> (n - 1 - i)) & 1);
  const flat = [...split(4, 4), ...split(bytes.length, 8), ...bytes.flatMap((b) => split(b, 8)), 0, 0, 0, 0];
  const data = Array.from({ length: flat.length / 8 }, (_, i) => flat.slice(i * 8, i * 8 + 8).reduce((a, b) => a * 2 + b, 0));
  while (data.length < 2 * BLOCK) data.push(data.length % 2 === (bytes.length + 2) % 2 ? 0xec : 0x11);
  const blocks = [data.slice(0, BLOCK), data.slice(BLOCK)];
  const spares = blocks.map(spare);
  // Van intercalados: una mancha estropea un poco de cada uno y no uno entero.
  const mixed = [...blocks[0].flatMap((_, i) => blocks.map((b) => b[i])), ...spares[0].flatMap((_, i) => spares.map((b) => b[i]))];
  return mixed.flatMap((b) => split(b, 8));
}

const MASKS: ((x: number, y: number) => boolean)[] = [
  (x, y) => (x + y) % 2 === 0,
  (_, y) => y % 2 === 0,
  (x) => x % 3 === 0,
  (x, y) => (x + y) % 3 === 0,
  (x, y) => ((y >> 1) + Math.floor(x / 3)) % 2 === 0,
  (x, y) => ((x * y) % 2) + ((x * y) % 3) === 0,
  (x, y) => (((x * y) % 2) + ((x * y) % 3)) % 2 === 0,
  (x, y) => (((x + y) % 2) + ((x * y) % 3)) % 2 === 0,
];

/** Cuánto le costaría leerlo a una cámara: rachas largas, bloques, falsas esquinas y desequilibrio. */
function clutter(on: (x: number, y: number) => boolean): number {
  let cost = 0;
  let dark = 0;
  for (const turned of [false, true]) {
    for (let a = 0; a < QR; a++) {
      const row = Array.from({ length: QR }, (_, b) => (turned ? on(a, b) : on(b, a)));
      const text = row.map(Number).join('');
      for (const run of text.match(/0{5,}|1{5,}/g) ?? []) cost += run.length - 2;
      cost += 40 * (text.match(/(?=10111010000|00001011101)/g)?.length ?? 0);
      if (turned) continue;
      dark += row.filter(Boolean).length;
      for (let b = 0; a + 1 < QR && b + 1 < QR; b++) if (row[b] === row[b + 1] && row[b] === on(b, a + 1) && row[b] === on(b + 1, a + 1)) cost += 3;
    }
  }
  return cost + 10 * Math.floor(Math.abs((dark * 20) / QR ** 2 - 10));
}

/** ¿Va en negro el cuadrito de esa columna y esa fila? */
export function qr(text: string): (x: number, y: number) => boolean {
  const cells = new Map<number, boolean>();
  const put = (x: number, y: number, dark: boolean) => cells.set(y * QR + x, dark);
  const ring = (cx: number, cy: number, reach: number, dark: (far: number) => boolean) => {
    for (let y = cy - reach; y <= cy + reach; y++) {
      for (let x = cx - reach; x <= cx + reach; x++) {
        if (x >= 0 && y >= 0 && x < QR && y < QR) put(x, y, dark(Math.max(Math.abs(x - cx), Math.abs(y - cy))));
      }
    }
  };
  for (let i = 0; i < QR; i++) {
    put(i, 6, i % 2 === 0);
    put(6, i, i % 2 === 0);
  }
  for (const [x, y] of [[3, 3], [QR - 4, 3], [3, QR - 4]]) ring(x, y, 4, (far) => far !== 2 && far !== 4);
  ring(QR - 7, QR - 7, 2, (far) => far !== 1);

  /** Los quince puntos que dicen qué máscara lleva, dos veces. */
  const label = (mask: number) => {
    let rest = mask << 10;
    for (let i = 14; i > 9; i--) if ((rest >> i) & 1) rest ^= 0x537 << (i - 10);
    const word = ((mask << 10) | rest) ^ 0x5412;
    for (let i = 0; i < 15; i++) {
      const dark = ((word >> i) & 1) === 1;
      put(8, i < 6 ? i : i < 8 ? i + 1 : QR - 15 + i, dark);
      put(i < 8 ? QR - 1 - i : i < 9 ? 7 : 14 - i, 8, dark);
    }
    put(8, QR - 8, true);
  };
  label(0);

  // Los datos suben y bajan de dos en dos columnas por donde no hay nada puesto.
  const fixed = new Set(cells.keys());
  const data = bits(text);
  const path: number[] = [];
  for (let right = QR - 1, up = true; right > 0; right -= 2, up = !up) {
    if (right === 6) right--;
    for (let k = 0; k < QR; k++) for (const x of [right, right - 1]) path.push((up ? QR - 1 - k : k) * QR + x);
  }
  const free = path.filter((cell) => !fixed.has(cell));
  const on = (x: number, y: number) => cells.get(y * QR + x)!;
  const wear = (mask: number) => {
    free.forEach((cell, i) => cells.set(cell, (data[i] === 1) !== MASKS[mask](cell % QR, Math.floor(cell / QR))));
    label(mask);
    return clutter(on);
  };
  const costs = MASKS.map((_, i) => wear(i));
  wear(costs.indexOf(Math.min(...costs)));
  return on;
}
