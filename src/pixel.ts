/**
 * El dibujo en píxeles: ruido, trama, luz y las piezas del ladronzuelo.
 * No toca el DOM, así que también lo usa `tools/icono.mjs` para pintar los iconos.
 *
 * Nada es una imagen: cada pieza tiene un relieve, la luz lo recorre y el resultado se
 * reduce a seis tonos. Donde se juntan dos tonos se mezclan con una trama de Bayer.
 */

/** Un color en OKLCH: tono, croma y luz. El resto de la paleta sale de aquí. */
export interface Tint {
  h: number;
  c: number;
  l: number;
}

/** Tonos de 0 (negro) a 5 (hueso). El 6 es el color robado tal cual. */
export type Tones = Int8Array;
const VIVID = 6;
const NONE = -1;

const clamp = (v: number, a = 0, b = 1) => (v < a ? a : v > b ? b : v);
const smooth = (a: number, b: number, v: number) => {
  const t = clamp((v - a) / (b - a));
  return t * t * (3 - 2 * t);
};

// ---------------------------------------------------------------- color

/** Luz, croma propio y cuánto se tiñe cada tono del color robado. */
const RAMP = [
  [0.145, 0.004, 0.08],
  [0.212, 0.006, 0.2],
  [0.312, 0.01, 0.4],
  [0.472, 0.02, 0.58],
  [0.69, 0.035, 0.5],
  [0.925, 0.022, 0.1],
];

function rgb(l: number, c: number, h: number): number {
  const a = c * Math.cos((h * Math.PI) / 180);
  const b = c * Math.sin((h * Math.PI) / 180);
  const L = (l + 0.3963377774 * a + 0.2158037573 * b) ** 3;
  const M = (l - 0.1055613458 * a - 0.0638541728 * b) ** 3;
  const S = (l - 0.0894841775 * a - 1.291485548 * b) ** 3;
  const byte = (v: number) => Math.round(255 * clamp(v <= 0.0031308 ? 12.92 * v : 1.055 * v ** (1 / 2.4) - 0.055));
  const r = byte(4.0767416621 * L - 3.3077115913 * M + 0.2309699292 * S);
  const g = byte(-1.2684380046 * L + 2.6097574011 * M - 0.3413193965 * S);
  const v = byte(-0.0041960863 * L - 0.7034186147 * M + 1.707614701 * S);
  return ((255 << 24) | (v << 16) | (g << 8) | r) >>> 0;
}

/** Los siete tonos como píxeles de `ImageData`. Con `bare`, sin teñir: hueso y mugre. */
export function palette(t: Tint, bare = false): Uint32Array {
  // Las sombras tiran un poco a frío, como en los juegos de 16 bits.
  const cool = (i: number) => (4 - i) * 5 * (t.h > 60 && t.h < 250 ? 1 : -1);
  return Uint32Array.from([...RAMP.map(([l, own, dyed], i) => (bare ? rgb(l, own, 92) : rgb(l, own + t.c * dyed, t.h + cool(i)))), rgb(t.l, t.c, t.h)]);
}

// ---------------------------------------------------------------- ruido y trama

const BAYER = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5].map((v) => (v + 0.5) / 16);
/** Umbral de la trama en ese píxel, de 0 a 1. */
export const bayer = (x: number, y: number) => BAYER[(y & 3) * 4 + (x & 3)];

/** Reparte un valor en tonos: bandas lisas y, entre una y otra, trama. */
const tone = (n: number, x: number, y: number, strip = 0.62) => {
  const whole = Math.floor(n);
  return whole + (clamp((n - whole - (1 - strip) / 2) / strip) > bayer(x, y) ? 1 : 0);
};

export function hash(x: number, y: number, seed = 0): number {
  let n = Math.imul(x | 0, 374761393) + Math.imul(y | 0, 668265263) + Math.imul(seed | 0, 1274126177);
  n = Math.imul(n ^ (n >>> 13), 1274126177);
  return ((n ^ (n >>> 16)) >>> 0) / 4294967296;
}
function noise(x: number, y: number, seed = 0): number {
  const xi = Math.floor(x);
  const yi = Math.floor(y);
  const u = smooth(0, 1, x - xi);
  const v = smooth(0, 1, y - yi);
  const top = hash(xi, yi, seed) * (1 - u) + hash(xi + 1, yi, seed) * u;
  const low = hash(xi, yi + 1, seed) * (1 - u) + hash(xi + 1, yi + 1, seed) * u;
  return top * (1 - v) + low * v;
}

// ---------------------------------------------------------------- relieve y luz

export interface Light {
  x: number;
  y: number;
  z: number;
  k: number;
}

type Fn = (x: number, y: number) => number;
interface Piece {
  /** Caja que la contiene: izquierda, arriba, derecha y abajo. */
  box: [number, number, number, number];
  /** Mayor que 0 dentro de la pieza. */
  in: Fn;
  height: Fn;
  /** Cuánto le afecta la luz y desde qué tono parte. */
  gain: number;
  base?: number;
  /** Costuras, puntos y sombras: suma o resta tonos. */
  detail?: Fn;
  /** Luz de canto que la separa del fondo. */
  rim?: number;
}

/** Una figura lista para iluminar: por píxel, hacia dónde mira y qué hace con la luz. */
interface Relief {
  w: number;
  h: number;
  /** 0 fuera; si no, el número de su pieza. */
  mat: Uint8Array;
  nx: Float32Array;
  ny: Float32Array;
  gain: Float32Array;
  base: Float32Array;
}

function relief(w: number, h: number, pieces: Piece[]): Relief {
  const r: Relief = { w, h, mat: new Uint8Array(w * h), nx: new Float32Array(w * h), ny: new Float32Array(w * h), gain: new Float32Array(w * h), base: new Float32Array(w * h) };
  // Cada altura se calcula una vez y solo donde hace falta: con un píxel de margen.
  const highs = pieces.map((p) => {
    const known = new Float32Array((w + 2) * (h + 2)).fill(NaN);
    return (x: number, y: number) => {
      const i = (y + 1) * (w + 2) + x + 1;
      return Number.isNaN(known[i]) ? (known[i] = p.height(x + 0.5, y + 0.5)) : known[i];
    };
  });
  for (let y = 0; y < h; y++) {
    for (let x = 0; x < w; x++) {
      const X = x + 0.5;
      const Y = y + 0.5;
      let at = pieces.length;
      while (--at >= 0) {
        const { box, in: inside } = pieces[at];
        if (X > box[0] && Y > box[1] && X < box[2] && Y < box[3] && inside(X, Y) > 0) break;
      }
      if (at < 0) continue;
      const p = pieces[at];
      const i = y * w + x;
      const high = highs[at];
      const dx = (high(x + 1, y) - high(x - 1, y)) / 2;
      const dy = (high(x, y + 1) - high(x, y - 1)) / 2;
      const len = Math.sqrt(dx * dx + dy * dy + 1);
      r.mat[i] = at + 1;
      r.nx[i] = -dx / len;
      r.ny[i] = -dy / len;
      r.gain[i] = p.gain;
      const back = Math.max(0, r.nx[i] * 0.8 - r.ny[i] * 0.35 - 0.5) * (p.rim ?? 0);
      r.base[i] = (p.base ?? 0) + back + (p.detail?.(X, Y) ?? 0);
    }
  }
  return r;
}

/** Ilumina la figura y la deja en tonos. */
function shade(r: Relief, light: Light, out: Tones = new Int8Array(r.w * r.h)): Tones {
  for (let i = 0, y = 0; y < r.h; y++) {
    for (let x = 0; x < r.w; x++, i++) {
      if (!r.mat[i]) {
        out[i] = NONE;
        continue;
      }
      const lx = light.x - x;
      const ly = light.y - y;
      const far = Math.sqrt(lx * lx + ly * ly + light.z * light.z);
      const nz = Math.sqrt(Math.max(0, 1 - r.nx[i] * r.nx[i] - r.ny[i] * r.ny[i]));
      const facing = Math.max(0, (r.nx[i] * lx + r.ny[i] * ly + nz * light.z) / far);
      const n = r.base[i] + r.gain[i] * light.k * facing ** 1.6 * clamp(1.25 - far / 170, 0.35, 1);
      out[i] = clamp(tone(n, x, y), 0, 5);
    }
  }
  return out;
}

/** Contorno por filas: [y, izquierda, derecha], unidas con curvas. */
type Rows = [number, number, number][];
type Outline = (y: number) => [number, number] | null;
function outline(rows: Rows): Outline {
  const known = new Map<number, [number, number] | null>();
  return (y) => {
    let r = known.get(y);
    if (r === undefined) known.set(y, (r = row(y)));
    return r;
  };
  function row(y: number): [number, number] | null {
    if (y < rows[0][0] || y > rows[rows.length - 1][0]) return null;
    let i = 0;
    while (i < rows.length - 2 && y > rows[i + 1][0]) i++;
    const [a, b, c, d] = [rows[Math.max(0, i - 1)], rows[i], rows[i + 1], rows[Math.min(rows.length - 1, i + 2)]];
    const span = c[0] - b[0];
    const t = (y - b[0]) / span;
    const side = (k: 1 | 2) => {
      const m1 = ((c[k] - a[k]) / (c[0] - a[0])) * span;
      const m2 = ((d[k] - b[k]) / (d[0] - b[0])) * span;
      return (2 * t ** 3 - 3 * t ** 2 + 1) * b[k] + (t ** 3 - 2 * t ** 2 + t) * m1 + (-2 * t ** 3 + 3 * t ** 2) * c[k] + (t ** 3 - t ** 2) * m2;
    };
    return [side(1), side(2)];
  }
}
const within = (o: Outline, x: number, y: number) => {
  const r = o(y);
  return r && x >= r[0] && x <= r[1] ? 1 : 0;
};
/** Distancia de cada punto al borde de un contorno; por fuera, en negativo. */
function toEdge(o: Outline, top: number, bottom: number): Fn {
  const ring: number[] = [];
  for (let y = top; y <= bottom; y += 1.5) ring.push(o(y)![1], y);
  for (let y = bottom; y >= top; y -= 1.5) ring.push(o(y)![0], y);
  const size = ring.length;
  const line = Float64Array.from([...ring, ring[0], ring[1]]);
  // Siempre se pregunta por centros de píxel: basta una casilla por píxel.
  const known = new Float32Array(128 * 128).fill(NaN);
  return (x, y) => {
    const key = ((y + 1) | 0) * 128 + ((x + 1) | 0);
    if (!Number.isNaN(known[key])) return known[key];
    let best = 1e9;
    for (let i = 0; i < size; i += 2) {
      const ax = line[i];
      const ay = line[i + 1];
      const ex = line[i + 2] - ax;
      const ey = line[i + 3] - ay;
      const t = clamp(((x - ax) * ex + (y - ay) * ey) / (ex * ex + ey * ey || 1));
      const dx = ax + ex * t - x;
      const dy = ay + ey * t - y;
      best = Math.min(best, dx * dx + dy * dy);
    }
    return (known[key] = Math.sqrt(best) * (within(o, x, y) ? 1 : -1));
  };
}
const dome = (x: number, y: number, cx: number, cy: number, rx: number, ry: number) => Math.sqrt(Math.max(0, 1 - ((x - cx) / rx) ** 2 - ((y - cy) / ry) ** 2));
/** Perfil redondeado: sube desde el borde y a `r` ya es plano. */
const bevel = (d: number, r: number) => (d < 0 ? d * 2 : Math.sqrt(1 - (1 - clamp(d / r)) ** 2) * r);

// ---------------------------------------------------------------- el ladronzuelo

/** Lienzo del personaje. El borde tras el que se asoma está en `ledge`; ahí abajo solo hay dedos. */
export const THIEF = { w: 124, h: 106, ledge: 86, eyes: 41 };
const MID = 62;

const HOOD: Rows = [
  [2, 73, 77], [4, 66, 82], [7, 57.5, 85], [11, 50, 85.5], [16, 43.5, 87], [23, 38, 89.5], [31, 34.5, 91],
  [40, 32.5, 91.5], [48, 32, 91.5], [55, 33, 91], [61, 35, 89.5], [66, 38, 87],
];
const HOLE: Rows = [[18, 58, 65], [20, 53.5, 70], [23, 49.5, 74], [28, 46, 77.5], [34, 44, 79.5], [41, 43, 80.5], [48, 43.5, 80], [54, 45.5, 78.5], [59, 49, 75.5], [63, 54.5, 70]];
const FACE: Rows = [[22, 56, 67], [24, 51.5, 71.5], [28, 48, 75.5], [34, 46, 78], [41, 45, 79], [48, 45.5, 78.5], [54, 47.5, 76.5], [59, 51.5, 73], [63, 57, 67]];

/** Cuatro dedos por encima de un borde: desplazamiento, largo y radio. */
const FINGERS = [[-10.4, 13.6, 2.9], [-3.5, 16.2, 3.2], [3.4, 15.6, 3.2], [10.2, 12.6, 2.9]];
interface Finger {
  k: number;
  x: number;
  top: number;
  end: number;
  r: number;
  /** Distancia al hueso del dedo. */
  d: number;
}
function finger(x: number, y: number, cx: number, top: number, side: 1 | -1, lift: number[] = []): Finger | null {
  for (let k = 0; k < 4; k++) {
    const [dx, long, r] = FINGERS[k];
    const fx = cx + dx * side;
    const ft = top + (k % 3 ? 0 : 1) - (lift[k] ?? 0);
    const end = ft + long;
    const d = Math.sqrt((x - fx) ** 2 + (y - clamp(y, ft + r, end - r)) ** 2);
    if (d < r) return { k, x: fx, top: ft, end, r, d };
  }
  return null;
}
/** Mitones: lana en los nudillos, dedos al aire y uñas negras. */
function mitten(box: Piece['box'], find: (x: number, y: number) => Finger | null): Piece[] {
  const known: (Finger | null)[] = [];
  const at = (x: number, y: number) => {
    const key = ((y + 1) | 0) * 128 + ((x + 1) | 0);
    return known[key] === undefined ? (known[key] = find(x, y)) : known[key];
  };
  const height: Fn = (x, y) => {
    const f = at(x, y);
    return f ? Math.sqrt(f.r ** 2 - f.d ** 2) * 1.1 + smooth(f.top + 7, f.top, y) * 1.6 : -2;
  };
  const cuff = (f: Finger, x: number) => f.top + 5.5 + (hash(Math.floor(x), f.k, 5) > 0.5 ? 1 : 0);
  const edge = (x: number, y: number) => {
    const f = at(x, y)!;
    return f.d > f.r - 1 ? (x > f.x ? -9 : -1.6) : 0;
  };
  return [
    { box, in: (x, y) => (at(x, y) ? 1 : 0), height, gain: 1.9, base: 3.2, detail: edge },
    { box, in: (x, y) => { const f = at(x, y); return f && y < cuff(f, x) ? 1 : 0; }, height, gain: 3.2, base: 0.5, detail: (x, y) => (Math.floor(x) + Math.floor(y) * 2) % 4 < 2 ? 0.25 : -0.4 },
    { box, in: (x, y) => { const f = at(x, y); return f && y > f.end - 4 && Math.abs(x - f.x) < f.r - 0.9 ? 1 : 0; }, height, gain: 1.6, base: -0.5 },
  ];
}

const turn = (x: number, y: number) => Math.atan2(y - 44, x - MID);
/** Cuánto se aleja un punto del rollo de tela del cuello. */
const collar = (x: number, y: number) => {
  const u = (x - MID) / 29;
  return Math.abs(u) < 1 ? y - (60 + 13.5 * Math.sqrt(1 - u * u) - Math.abs(u) * 2) : 99;
};
/** Los cordones, con su nudo al final. */
const CORDS = [{ x: 50, y: 73, end: 84.5, lean: -0.1 }, { x: 73, y: 74, end: 81.5, lean: 0.12 }];
const cord = (x: number, y: number) => CORDS.find((c) => y > c.y && y < c.end && Math.abs(x - c.x - (y - c.y) * c.lean) < (y > c.end - 3 ? 1.6 : 1.05));

const BADGE = {
  x: 80,
  y: 69,
  rows: ['....66666....', '..666666666..', '.66666666666.', '.60606660606.', '6660666660666', '6606066606066', '6666666666666', '6660666660666', '6660000000666', '.66666006666.', '.66666006666.', '..666666666..', '....66666....'],
};

let body: Relief | undefined;
/** La figura sin manos: capucha, pasamontañas, cuello y hombros. */
function build(): Relief {
  const hood = outline(HOOD);
  const hole = outline(HOLE);
  const face = outline(FACE);
  const outer = toEdge(hood, 2, 66);
  const inner = toEdge(hole, 18, 63);
  const { w, ledge } = THIEF;
  const shoulders: Fn = (x, y) => Math.max(30 * dome(x, y, 31, 94, 28, 33), 30 * dome(x, y, 93, 94, 28, 33), 25 * dome(x, y, MID, 98, 36, 42));
  return relief(w, ledge, [
    // Hombros y pecho, con los pliegues que bajan del cuello.
    {
      box: [0, 55, w, ledge],
      in: shoulders,
      height: (x, y) => shoulders(x, y) + Math.sin((x - MID) * 0.34 + (y - 62) * 0.24 * Math.sign(x - MID) + Math.sin(y * 0.23) * 1.3) * 1.6 * smooth(58, 74, y),
      gain: 3.9,
      rim: 2,
      detail: (x, y) => -2.4 * smooth(16, 0, Math.abs(collar(x, y)) - 5),
    },
    // Capucha: tela que cae, dobladillo y pespunte.
    {
      box: [31, 2, 93, 66],
      in: (x, y) => within(hood, x, y),
      height: (x, y) => {
        const a = outer(x, y);
        const b = Math.max(0, -inner(x, y));
        const t = turn(x, y);
        const folds = Math.sin(t * 6.5 + Math.sin(t * 3 + 0.6) * 1.7 + b * 0.16) + 0.6 * Math.sin(t * 12 + b * 0.35 + 2);
        const tip = Math.sin(x * 0.5 + y * 0.9) * 1.1 * smooth(16, 6, y);
        return bevel(a, 7.5) + folds * 1.2 * smooth(1, 5, a) * smooth(2.8, 6.5, b) + tip * smooth(0, 4, a) + (b > 0 && b < 3.4 ? 1.5 * Math.sin((Math.PI * b) / 3.4) + 1.2 : 0);
      },
      gain: 4.7,
      rim: 2.2,
      detail: (x, y) => {
        const b = -inner(x, y);
        if (b > 3.1 && b < 4.2) return -1.7;
        if (b > 1.2 && b < 2.2 && Math.round(turn(x, y) * 26) & 1) return -0.8;
        return 0;
      },
    },
    { box: [42, 18, 81, 63], in: (x, y) => within(hole, x, y), height: () => 0, gain: 0 },
    // Pasamontañas de punto. La capucha le da sombra por arriba.
    {
      box: [44, 22, 80, 63],
      in: (x, y) => within(face, x, y),
      height: (x, y) => 17 * dome(x, y, MID, 42, 19.5, 25),
      gain: 3.2,
      detail: (x, y) => {
        const X = Math.floor(x);
        const Y = Math.floor(y);
        return ((X + ((Y >> 1) & 1) * 2) % 4 < 2 ? 0.25 : -0.3) * (Y & 1 ? 1 : 0.4) - 1.9 * smooth(42, 22, y);
      },
    },
    {
      box: [33, 50, 91, 80],
      in: (x, y) => 5.2 - Math.abs(collar(x, y)),
      height: (x, y) => Math.sqrt(Math.max(0, 1 - (collar(x, y) / 5.2) ** 2)) * 6 + Math.sin(x * 0.55 + collar(x, y) * 0.5) * 0.7,
      gain: 4.4,
      rim: 1,
    },
    { box: [46, 73, 78, ledge], in: (x, y) => (cord(x, y) ? 1 : 0), height: (x, y) => { const c = cord(x, y); return c ? -Math.abs(x - c.x - (y - c.y) * c.lean) * 2 : 0; }, gain: 1.8, base: 2.7, detail: (_, y) => (Math.floor(y) % 3 ? 0 : -1.2) },
  ]);
}

/** Él, iluminado y con su gesto. Mide `THIEF.w` por `THIEF.ledge`. */
export function thief(light: Light, look: Look): Tones {
  const out = shade((body ??= build()), light);
  face(out, look);
  pin(out);
  return out;
}

/** Las dos manos van aparte: siguen agarradas aunque él se agache. */
export const GRIP = { y: THIEF.ledge - 8, h: 28 };
const grips: Relief[] = [];
/** `up` es el dedo que levanta al tamborilear, de 0 a 3; -1, ninguno. */
export function hands(light: Light, up = -1): Tones {
  const lift = [0, 1, 2, 3].map((k) => (k === up ? 3 : 0));
  grips[up + 1] ??= relief(
    THIEF.w,
    GRIP.h,
    mitten([0, 0, THIEF.w, GRIP.h], (x, y) => (x < MID ? finger(x, y, 23.5, 4, 1, lift) : finger(x, y, 100.5, 4, -1, lift))),
  );
  return shade(grips[up + 1], { ...light, y: light.y - GRIP.y });
}

// ---------------------------------------------------------------- la cara

export type Mood = 'sly' | 'busy' | 'happy' | 'scared';

/** Por ojo: párpado de arriba (0 cerrado, 1 abierto), de abajo, y cuánto se inclina. */
const EYES: Record<Mood, { open: [number, number]; low: number; slant: number; iris: number; drop: number }> = {
  sly: { open: [0.56, 0.78], low: 0.1, slant: 0.13, iris: 2.7, drop: 0 },
  busy: { open: [0.5, 0.5], low: 0.18, slant: 0, iris: 2.7, drop: 2 },
  happy: { open: [1, 1], low: 0.36, slant: -0.05, iris: 3, drop: -1 },
  scared: { open: [1.15, 1.15], low: -0.1, slant: -0.1, iris: 1.6, drop: 0 },
};

export interface Look {
  mood: Mood;
  /** Hacia dónde mira, de -1 a 1. */
  x: number;
  y: number;
  /** 0 abiertos, 1 cerrados. */
  shut: number;
}

/** Pinta ojos y boca sobre los tonos ya iluminados. */
function face(out: Tones, look: Look) {
  const { w } = THIEF;
  const e = EYES[look.mood];
  const RX = 8.4;
  const RY = 6.4;
  for (const side of [0, 1]) {
    const cx = MID + 0.5 + (side ? 10 : -10);
    const cy = THIEF.eyes;
    const sign = side ? 1 : -1;
    const open = e.open[side] * (1 - look.shut) + 0.06 * look.shut;
    const px = Math.round(cx + look.x * 3.6);
    const py = Math.round(cy + e.drop + look.y * 1.9 + 0.4);
    for (let y = cy - 9; y <= cy + 9; y++) {
      for (let x = Math.floor(cx - 11); x <= cx + 11; x++) {
        const X = x + 0.5 - cx;
        const Y = y + 0.5 - cy;
        const ring = (X / RX) ** 2 + (Y / RY) ** 2;
        const i = y * w + x;
        if (ring > 1.42) continue;
        if (ring > 1.02) {
          // El borde del agujero: la luz da en el de abajo.
          out[i] = Y < 0 ? (ring < 1.25 ? 2 : 1) : ring < 1.25 ? 3 : 2;
          continue;
        }
        const lid = -RY + (1 - open) * RY * 1.75 + sign * -X * e.slant;
        const low = RY - e.low * RY * 1.3 - (e.low > 0.3 ? (1 - (X / RX) ** 2) * 1.4 : 0);
        if (Y < lid - 1) out[i] = 2;
        else if (Y < lid) out[i] = 0;
        else if (Y > low + 0.6) out[i] = 2;
        else if (Y > low - 0.4) out[i] = 1;
        else {
          const r = Math.hypot(x + 0.5 - px, y + 0.5 - py);
          out[i] = look.shut > 0.8 || r > e.iris + 1.1 ? (Y < lid + 1 || ring > 0.86 ? 4 : 5) : r > e.iris ? VIVID : 0;
          if (x === px - 1 && y === py - 2 && out[i] === 0) out[i] = 5;
        }
      }
    }
  }
  mouth(out, look.mood);
}

function mouth(out: Tones, mood: Mood) {
  const { w } = THIEF;
  for (let y = 48; y < 62; y++) {
    for (let x = 48; x < 78; x++) {
      const i = y * w + x;
      const X = x + 0.5 - (MID + 0.5);
      const Y = y + 0.5 - 55;
      const ring = (X / 11) ** 2 + (Y / 5) ** 2;
      if (ring > 1.32) continue;
      if (ring > 1) {
        out[i] = Y > 0 ? 2 : 1;
        continue;
      }
      out[i] = 0;
      const gap = (x - 48) % 4 === 0;
      if (mood === 'sly') {
        // Media sonrisa: sube hacia un lado y enseña los dientes.
        const line = 1.9 - ((X + 9) / 18) ** 2 * 5.2;
        const wide = X < -8.5 ? 0 : 0.5 + 1.35 * smooth(-5, 4, X) * smooth(10.5, 7, X);
        if (Math.abs(Y - line) < wide) out[i] = X < -1 ? 3 : gap ? 1 : 5;
      } else if (mood === 'happy') {
        const line = 2.4 - (X / 9.6) ** 2 * 4.4;
        const wide = 2.7 * Math.sqrt(Math.max(0, 1 - (X / 10) ** 2));
        if (Math.abs(Y - line) < wide) out[i] = gap ? 1 : Y - line < 1.2 ? 5 : 4;
        if (x > 64 && x < 68 && out[i] > 1) out[i] = VIVID;
        if (x > 68 && x < 72 && out[i] > 1) out[i] = 0;
      } else if (mood === 'busy') {
        if (Math.abs(Y) < 0.6 && Math.abs(X) < 7) out[i] = 3;
        // La lengua, de concentrado.
        if (X > 1.5 && X < 5.6 && Y > 0.4 && Y < (X > 2.5 && X < 4.6 ? 4 : 3)) out[i] = VIVID;
      } else if (Math.abs(X) < 8 && Math.abs(Y) < 2.8) {
        out[i] = Math.abs(Y) < 0.6 || (x - 48) % 3 === 0 ? 1 : 5;
      }
    }
  }
}

/** La chapa del pecho: siempre del color robado, le dé la luz que le dé. */
function pin(out: Tones) {
  BADGE.rows.forEach((row, y) => {
    for (let x = 0; x < row.length; x++) if (row[x] !== '.') out[(BADGE.y + y) * THIEF.w + BADGE.x + x] = Number(row[x]);
  });
}

// ---------------------------------------------------------------- una mano suelta

export const HAND = { w: 29, h: 21 };
/** Una mano suelta, para las tarjetas y el recorte. */
export function hand(up = -1): Tones {
  const at = (x: number, y: number) => finger(x, y, 14.5, 3, 1, [0, 1, 2, 3].map((k) => (k === up ? 3 : 0)));
  return shade(relief(HAND.w, HAND.h, mitten([0, 0, HAND.w, HAND.h], at)), { x: 2, y: -26, z: 34, k: 1.35 });
}

// ---------------------------------------------------------------- la pared

/** Pared sucia con un foco. `x`, `y` y `r` son el centro y el radio de la luz. */
export function wall(w: number, h: number, x: number, y: number, r: number): Float32Array {
  const out = new Float32Array(w * h);
  for (let j = 0, i = 0; j < h; j++) {
    for (let k = 0; k < w; k++, i++) {
      // El ruido va anclado al centro: al cambiar el ancho, la mugre no se mueve.
      const u = k - x + 400;
      const v = j + 400;
      const grime = 0.62 * noise(u * 0.045, v * 0.06, 3) + 0.38 * noise(u * 0.1, v * 0.13, 4);
      const far = Math.sqrt((k - x) ** 2 + (j - y) ** 2);
      let n = 0.86 + (grime - 0.5) * 1.5;
      if (far < r * 1.7) n += smooth(r, r - 14, far) * 1.4 + smooth(r * 1.7, r * 0.2, far) * 0.62;
      if (grime > 0.42) n += (noise(u * 0.3, v * 0.24, 9) - 0.5) * 1.5 * smooth(0.42, 0.68, grime);
      // Churretes que bajan.
      n -= Math.max(0, noise(u * 0.3, v * 0.026, 21) - 0.76) * 5;
      out[i] = n;
    }
  }
  return out;
}

/** Una grieta que baja a trompicones desde `x`, `y`. */
export function crack(n: Float32Array, w: number, h: number, x: number, y: number, long: number, lean: number, seed: number) {
  for (let i = 0; i < long && y < h; i++) {
    const px = Math.round(x);
    const at = Math.round(y) * w + px;
    if (px > 0 && px < w - 1 && y >= 0) {
      n[at] -= 2.4;
      n[at + 1] += 0.75;
    }
    if (hash(i, seed, 4) > 0.9 && long > 14) crack(n, w, h, x, y, long * 0.4, -lean * 1.6 + (hash(i, seed, 5) - 0.5), seed + i + 1);
    x += lean + (hash(i, seed, 1) - 0.5) * 1.7;
    y += hash(i, seed, 2) > 0.25 ? 1 : 0;
  }
}

/** Palotes de tiza: uno por cada botín, de cinco en cinco. */
export function tally(out: Tones, w: number, h: number, count: number, spots: [number, number][]) {
  const chalk = (x: number, y: number) => {
    if (x < 0 || y < 0 || x >= w || y >= h || hash(x, y, 31) < 0.16) return;
    out[y * w + x] = hash(x, y, 32) < 0.3 ? 3 : 4;
  };
  spots.slice(0, Math.ceil(count / 5)).forEach(([x, y], g) => {
    const left = count - g * 5;
    const wobble = (k: number) => Math.round((hash(g, k, 33) - 0.5) * 2);
    for (let k = 0; k < Math.min(4, left); k++) for (let j = 0; j < 8; j++) chalk(x + k * 3 + (j > 4 ? wobble(k) : 0), y + j + wobble(k + 9));
    if (left >= 5) for (let k = -2; k < 12; k++) chalk(x + k, y + 6 - Math.round(k * 0.42));
  });
}

/** Tono de un punto de pared. */
export const plaster = (n: number, x: number, y: number) => clamp(tone(n, x, y, 0.56), 0, 3);

// ---------------------------------------------------------------- el saco

export const SACK = { w: 112, h: 80 };
const PATCH = ['..4..4..4..4...', '.22222222222222', '4222222222222224', '.22222222222222', '.22222222222222', '4222222222222224', '.22222222222222', '.22222222222222', '4222222222222224', '.22222222222222', '..4..4..4..4...'];

/** Un saco de arpillera abierto, vacío y medio caído. */
export function sack(): Tones {
  const { w, h } = SACK;
  const shape = outline([[15, 28, 79], [21, 27, 80], [29, 28, 81], [37, 25, 85], [46, 17, 92], [56, 9, 99], [65, 6, 102], [72, 9, 100], [77, 19, 90]]);
  const edge = toEdge(shape, 15, 77);
  const lip = (x: number, y: number) => ((x - 53.5) / 26) ** 2 + ((y - 15 - (x - 53) * 0.045) / 7.6) ** 2;
  const out = shade(
    relief(w, h, [
      {
        box: [0, 14, w, h],
        in: (x, y) => within(shape, x, y),
        height: (x, y) => {
          const r = shape(clamp(y, 15, 77))!;
          const u = (x - (r[0] + r[1]) / 2) / (r[1] - r[0]);
          const drape = Math.sin(u * 17 + Math.sin(y * 0.11) * 1.5) * 2.1 * smooth(74, 34, y);
          const slump = Math.sin(y * 0.42 + Math.sin(u * 6 + 1) * 2) * 1.7 * smooth(36, 58, y);
          return bevel(edge(x, y), 15) + drape + slump;
        },
        gain: 4.5,
        rim: 4,
        detail: (x, y) => ((Math.floor(x) + Math.floor(y)) & 1 ? 0.22 : -0.3) - 1.5 * smooth(9, 0, y - 22),
      },
      { box: [20, 4, 90, 27], in: (x, y) => 1.18 - lip(x, y), height: (x, y) => 4 * Math.sqrt(Math.max(0, 1 - ((Math.sqrt(lip(x, y)) - 0.96) / 0.14) ** 2)) + Math.sin(x * 0.7) * 0.5, gain: 4.6, base: 0.3 },
      { box: [20, 4, 90, 27], in: (x, y) => 0.8 - lip(x, y), height: () => 0, gain: 0 },
    ]),
    { x: 20, y: -30, z: 50, k: 1.3 },
  );
  PATCH.forEach((row, y) => {
    for (let x = 0; x < row.length; x++) if (row[x] !== '.') out[(48 + y) * w + 60 + x] = row[x] === '4' ? 4 : (x + y) & 1 ? 2 : 1;
  });
  return out;
}

/** La única que vive dentro. Dos fotogramas: alas arriba y alas abajo. */
export const MOTH = [
  ['44.......44', '4344...4434', '43344.44334', '.433454334.', '..4335334..', '...43534...', '...4.5.4...', '...........'],
  ['...........', '...........', '....4.4....', '..4435344..', '.433353334.', '43344544334', '444..5..444', '...........'],
];
