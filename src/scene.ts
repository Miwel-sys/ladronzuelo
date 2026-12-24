import { BRAND, paint } from './art';
import { GRIP, THIEF, bayer, crack, hands, hash, palette, plaster, tally, thief, wall, type Light, type Look, type Mood, type Tint, type Tones } from './pixel';
import { $, h } from './util';

/**
 * La escena del panel: la pared, el titular pintado en ella y él, asomado al campo o a la
 * foto. Son dos lienzos con la misma rejilla: la pared va debajo de los controles y él,
 * con sus dedos, por encima. Solo se repinta cuando algo cambia.
 */
const { w: W, h: H, ledge: LEDGE } = THIEF;
/** Hasta dónde se deshace la pared por fuera del panel. */
const BLEED = 9;
/** De cuerpo entero cuando no hay nada; con un enlace, solo los ojos por encima de la foto. */
const POSES = { whole: { tall: LEDGE, drop: 0 }, peek: { tall: 27, drop: 33 } };
const LAMP: Light = { x: 26, y: -14, z: 52, k: 1.3 };

const pane = $('pane');
const back = $<HTMLCanvasElement>('wall');
const front = h('canvas', { width: W, height: H });
const calm = matchMedia('(prefers-reduced-motion: reduce)');

const sleep = (ms: number) => new Promise((done) => setTimeout(done, ms));

// ---------------------------------------------------------------- color

let ink = palette(BRAND, true);
let old = ink;
let shown: Tint = BRAND;
/** Por dónde va la mancha, de 0 a 1, y de dónde sale. */
let spread = 1;
let source = { x: 0, y: 0, reach: 1 };
/** Con la policía encima, qué lado va en rojo; -1, ninguno. */
let siren = -1;
/** Cambia con cada color nuevo: quien estuviera con el anterior, lo deja. */
let coat = 0;
const POLICE = [palette({ h: 24, c: 0.17, l: 0.66 }), palette({ h: 262, c: 0.17, l: 0.66 })];

function dyeAt(x: number, y: number): Uint32Array {
  if (siren >= 0) return POLICE[(x - (at.x + W / 2) + (bayer(x, y) - 0.5) * 30 < 0 ? 0 : 1) ^ siren];
  if (spread >= 1) return ink;
  const far = Math.sqrt((x - source.x) ** 2 + (y - source.y) ** 2) / source.reach;
  return far + (bayer(x, y) - 0.5) * 0.3 < spread * 1.3 - 0.15 ? ink : old;
}

/** Tiñe el panel. Con `from`, el color sale de ahí y se come la pared en trama. */
export function dye(t: Tint, from?: Element) {
  const mine = ++coat;
  if (siren >= 0) lamp = LAMP;
  siren = -1;
  if (t === shown || (Math.abs(t.h - shown.h) < 4 && Math.abs(t.c - shown.c) < 0.02)) return render();
  shown = t;
  old = ink;
  ink = palette(t, t === BRAND);
  spread = 1;
  if (!from || calm.matches || document.hidden) {
    paint(pane, t);
    return render();
  }
  const r = from.getBoundingClientRect();
  const b = back.getBoundingClientRect();
  const px = b.width / cols;
  source = { x: (r.left + r.width / 2 - b.left) / px, y: (r.top + r.height / 2 - b.top) / px, reach: 0 };
  source.reach = Math.hypot(Math.max(source.x, cols - source.x), Math.max(source.y, rows - source.y));
  spread = 0;
  const start = performance.now();
  const step = (now: number) => {
    if (mine !== coat) return;
    spread = Math.min(1, Math.max(0, (now - start) / 620));
    // Los controles cambian cuando la mancha ya los ha tapado.
    if (spread > 0.45) paint(pane, t);
    render();
    if (spread < 1) requestAnimationFrame(step);
  };
  requestAnimationFrame(step);
}

/** Rojo y azul contra la pared, unas cuantas vueltas. */
export async function police() {
  dye(BRAND);
  const mine = coat;
  for (let k = 0; k < (calm.matches ? 1 : 8); k++) {
    if (mine !== coat) return;
    siren = k & 1;
    lamp = { ...LAMP, x: k & 1 ? 104 : 20 };
    render();
    await sleep(230);
  }
}

// ---------------------------------------------------------------- la pared

let unit = 4;
let cols = 1;
let rows = 1;
/** Esquina de su lienzo sobre la pared, en píxeles del dibujo. */
let at = { x: 0, y: 0 };
let pose = POSES.whole;
let plane: Tones = new Int8Array(1);
let done = '';
let robbed = 0;

const brush = h('canvas');
/** Las letras son de píxel: a 24 px, cada punto de la fuente es uno del dibujo. */
function stencil(text: string) {
  const pen = brush.getContext('2d', { willReadFrequently: true })!;
  const font = '24px "Ladronzuelo"';
  pen.font = font;
  const w = Math.ceil(pen.measureText(text).width) + 2;
  brush.width = w;
  brush.height = 30;
  pen.font = font;
  pen.fillText(text, 1, 21);
  const { data } = pen.getImageData(0, 0, w, 30);
  return { w, on: (x: number, y: number) => x >= 0 && x < w && y >= 0 && y < 30 && data[(y * w + x) * 4 + 3] > 127 };
}

/** Pinta una línea del titular, un poco desconchada. */
function daub(text: string, left: number, top: number, seed: number) {
  const { w, on } = stencil(text);
  const put = (x: number, y: number, t: number) => {
    const px = left + x;
    const py = top + y;
    if (px >= 0 && py >= 0 && px < cols && py < rows) plane[py * cols + px] = t;
  };
  for (let x = 0; x < w; x++) {
    for (let y = 0; y < 30; y++) {
      if (!on(x, y)) continue;
      const chip = hash(x >> 1, y >> 1, 40 + seed) < 0.02 || hash(x, y, 41 + seed) < 0.01;
      put(x, y, chip ? 3 : 5);
    }
  }
}

/** Coloca la escena según el sitio que haya y la pinta. Hay que llamarla si algo se mueve. */
export function stage() {
  const s = devicePixelRatio;
  const whole = /empty|error/.test(pane.dataset.state!);
  const next = whole ? POSES.whole : POSES.peek;
  const lines = [...$('ask').children] as HTMLElement[];
  const wide = (pane.clientWidth * s) / (W - 2);
  // Lo que ocupa lo demás: en el móvil los botones son más grandes.
  const rest = Number(pane.dataset.rest ?? 250);
  const tall = whole ? ((innerHeight - rest - $('engines').offsetHeight) * s) / (LEDGE + 23 * lines.length) : 99;
  unit = Math.max(2, Math.floor(Math.min(wide, tall, 3.7 * s)));
  const px = unit / s;
  pane.style.setProperty('--u', `${px}px`);
  pane.style.setProperty('--tall', String(next.tall));

  const box = pane.getBoundingClientRect();
  if (!box.width) return;
  let spot = front.parentElement!.getBoundingClientRect();
  // En una ventana baja él no cabe, pero la pared hay que pintarla igual.
  if (!spot.width) spot = new DOMRect(box.left, box.top, box.width, 0);
  const moved = next !== pose;
  pose = next;

  // Todo cae en la misma rejilla y en píxeles enteros de pantalla.
  const left = Math.round((spot.left + spot.width / 2) * s - (W * unit) / 2);
  const top = Math.round(spot.bottom * s) - LEDGE * unit;
  front.style.cssText = `left:${left / s - spot.left}px;top:${top / s - spot.top}px;width:${W * px}px;height:${H * px}px`;
  at = { x: Math.ceil((left - box.left * s) / unit), y: Math.ceil((top - box.top * s) / unit) };
  const x0 = left - at.x * unit;
  const y0 = top - at.y * unit;
  const right = (box.right * s - x0) / unit;
  const bottom = (box.bottom * s - y0) / unit;
  // En una ventana estrecha el resto queda debajo, no al lado.
  const stacked = box.right > innerWidth - 60;
  cols = Math.ceil(right) + (stacked ? 0 : BLEED);
  rows = Math.ceil(bottom) + (stacked ? BLEED : 0);
  back.style.cssText = `left:${x0 / s + scrollX}px;top:${y0 / s + scrollY}px;width:${cols * px}px;height:${rows * px}px`;

  const key = [cols, rows, at.x, at.y, whole, robbed, ...lines.map((l) => l.textContent)].join();
  if (key !== done) {
    done = key;
    back.width = cols;
    back.height = rows;
    const midX = at.x + W / 2;
    const n = wall(cols, rows, midX, at.y + (whole ? 44 : THIEF.eyes + pose.drop), whole ? 58 : 44);
    crack(n, cols, rows, midX + 52, -3, 62, -0.3, 7);
    crack(n, cols, rows, midX - 66, at.y + 60, 40, 0.35, 12);
    plane = new Int8Array(cols * rows);
    for (let y = 0, i = 0; y < rows; y++) for (let x = 0; x < cols; x++, i++) plane[i] = plaster(n[i], x, y);
    if (whole) {
      const spots = [0, 1, 2].flatMap((j) => [[at.x + 1, at.y + 22 + j * 12], [at.x + 109, at.y + 22 + j * 12]] as [number, number][]);
      tally(plane, cols, rows, Math.min(robbed, 30), spots);
      lines.forEach((l, i) => {
        const r = l.getBoundingClientRect();
        daub(l.textContent!, Math.round((r.left * s - x0) / unit), Math.round((r.top * s - y0) / unit), i);
      });
    }
    // El borde se desmorona: trama cada vez más suelta, a distinta altura en cada tramo.
    for (let y = 0; y < rows; y++) {
      for (let x = stacked ? 0 : Math.floor(right) - 6; x < cols; x++) {
        const [along, edge] = stacked ? [x, y - bottom] : [y, x - right];
        const rough = hash(along >> 2, 51) * 4 + hash(along >> 4, 52) * 5;
        if (edge + rough > 0 && (edge + rough) / (BLEED + 2) > bayer(x, y) * 0.95) plane[y * cols + x] = -1;
      }
    }
  }
  if (moved) rise();
  render();
}

// ---------------------------------------------------------------- pintar

const wallInk = back.getContext('2d')!;
const frontInk = front.getContext('2d')!;
const figure = new ImageData(W, H);

function render() {
  const image = new ImageData(cols, rows);
  const px = new Uint32Array(image.data.buffer);
  for (let y = 0, i = 0; y < rows; y++) for (let x = 0; x < cols; x++, i++) if (plane[i] >= 0) px[i] = dyeAt(x, y)[plane[i]];
  wallInk.putImageData(image, 0, 0);
  renderThief();
}

let lamp = LAMP;
const look: Look = { mood: 'sly', x: 0, y: 0.3, shut: 0 };
let drop = 0;
/** Cuánto ha soltado el borde: 0 agarrado, 3 escondido. */
let loose = 0;
let tapping = -1;

function renderThief() {
  const px = new Uint32Array(figure.data.buffer);
  px.fill(0);
  const body = drop < LEDGE ? thief({ ...lamp, y: lamp.y - drop }, look) : null;
  const held = loose < 3 ? hands(lamp, tapping) : null;
  const lift = loose * 5;
  const finger = (x: number, y: number) => (held && x >= 0 && y + lift >= GRIP.y && y + lift < H ? held[(y + lift - GRIP.y) * W + x] : -1);
  for (let y = LEDGE - pose.tall, i = y * W; y < H; y++) {
    for (let x = 0; x < W; x++, i++) {
      let t = finger(x, y);
      if (t < 0 && body && y < LEDGE && y >= drop) t = body[(y - drop) * W + x];
      if (t >= 0) px[i] = dyeAt(x + at.x, y + at.y)[t];
      // La sombra de los dedos sobre lo que agarran.
      else if (y >= LEDGE && finger(x - 1, y - 1) >= 0) px[i] = 0x66000000;
    }
  }
  frontInk.putImageData(figure, 0, 0);
}

let asked = 0;
const soon = () => {
  cancelAnimationFrame(asked);
  asked = requestAnimationFrame(renderThief);
};

// ---------------------------------------------------------------- lo que hace

let base: Mood = 'sly';
let turn = 0;

/** Se agacha y vuelve a asomar, a saltos de píxel. */
async function rise() {
  const mine = ++turn;
  const end = pose.drop;
  if (calm.matches || document.hidden) {
    drop = end;
    loose = 0;
    return;
  }
  const steps = [LEDGE, LEDGE, 64, 44, 24, 12, 5, 0, -2, 0].map((d) => Math.max(end - 3, end + Math.round((d * (LEDGE - end)) / LEDGE)));
  for (const [k, d] of steps.entries()) {
    drop = Math.max(0, d);
    loose = k < 2 ? 3 : k < 3 ? 2 : k < 4 ? 1 : 0;
    renderThief();
    await sleep(38);
    if (mine !== turn) return;
  }
}

let blinking = 0;
async function blink(change?: () => void) {
  const mine = ++blinking;
  for (const shut of [0.6, 1, 0.5, 0]) {
    look.shut = shut;
    if (shut === 1) change?.();
    renderThief();
    await sleep(42);
    if (mine !== blinking) return change?.();
  }
}

let later = 0;
let busy = 0;
/** Cambia el gesto. Con `ms`, vuelve solo al de antes. */
export function mood(next: Mood, ms = 0) {
  clearTimeout(later);
  if (ms) later = window.setTimeout(() => wear(base), ms);
  else base = next;
  wear(next);
}
function wear(next: Mood) {
  if (look.mood === next) return;
  clearInterval(busy);
  tapping = -1;
  blink(() => (look.mood = next));
  if (next !== 'busy' || calm.matches) return;
  // Lee de lado a lado y tamborilea mientras espera.
  let k = 0;
  busy = window.setInterval(() => {
    k++;
    look.x = [-1, -1, -1, 0, 0, 1, 1, 1][(k >> 1) % 8];
    look.y = 0.6;
    tapping = k % 9 < 4 ? k % 9 : -1;
    if (!document.hidden) renderThief();
  }, 110);
}

/** Cambia el titular de la pared. */
export function say(...lines: string[]) {
  $('ask').replaceChildren(...lines.flatMap((l, i) => [i ? ' ' : '', h('span', {}, l)]));
}

/** Cuántas llevamos: se apuntan con tiza en la pared. */
export function robberies(n: number) {
  if (n === robbed) return;
  robbed = n;
  stage();
}

export function mountScene(url: HTMLInputElement) {
  $('thief').append(front);
  paint(pane, BRAND);
  const sizes = new ResizeObserver(stage);
  sizes.observe(pane);
  sizes.observe($('engines'));
  addEventListener('resize', stage);
  pane.addEventListener('scroll', stage, { passive: true });

  // Mira al ratón y se deja alumbrar por él; mientras escribes, mira el cursor del texto.
  const watch = (x: number, y: number, light: boolean) => {
    const r = front.getBoundingClientRect();
    const px = r.width / W;
    if (!px) return;
    const X = (x - r.left) / px;
    const Y = (y - r.top) / px;
    if (look.mood !== 'busy') {
      const far = Math.max(26, Math.hypot(X - W / 2, Y - THIEF.eyes - drop));
      look.x = (X - W / 2) / far;
      look.y = (Y - THIEF.eyes - drop) / far;
    }
    if (light && siren < 0) {
      // Lejos del panel manda la lámpara; cerca, la linterna que llevas en la mano.
      const near = Math.max(0, 1 - Math.max(0, X - W - 10) / 60);
      const go = (from: number, to: number) => Math.round(from + (to - from) * near);
      lamp = { x: go(LAMP.x, X), y: go(LAMP.y, Y), z: LAMP.z, k: LAMP.k };
    }
    soon();
  };
  addEventListener('pointermove', (e) => watch(e.clientX, e.clientY, true), { passive: true });
  document.documentElement.addEventListener('pointerleave', () => {
    lamp = LAMP;
    soon();
  });
  const caret = () => {
    const r = url.getBoundingClientRect();
    watch(r.left + 20 + Math.min(1, (url.selectionStart ?? 0) / 48) * (r.width - 40), r.top + r.height / 2, false);
  };
  url.addEventListener('input', caret);
  url.addEventListener('focus', caret);

  const now = () => {
    if (!document.hidden && document.hasFocus() && look.mood !== 'busy') blink();
    setTimeout(now, 3500 + Math.random() * 5000);
  };
  setTimeout(now, 2500);
}
