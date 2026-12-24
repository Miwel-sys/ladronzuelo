import { api, type PhoneState } from './api';
import { BRAND, paint } from './art';
import { t } from './i18n';
import { GRIP, THIEF, bayer, hands, hash, palette, plaster, thief, wall, type Light } from './pixel';
import { QR, qr } from './qr';
import { save, settings } from './settings';
import { $, act, h } from './util';

/**
 * La pestaña del móvil: él sujeta un papel con el código. Al abrirla se enciende la puerta,
 * que se queda abierta hasta que se apague o se cierre la aplicación.
 */
const LAMP: Light = { x: 26, y: -14, z: 52, k: 1.3 };
/** Cada cuadrito del código, en píxeles del dibujo, y el papel en blanco que lo rodea. */
const DOT = 3;
const EDGE = 4 * DOT;
/** Lo que tapan los dedos por arriba. */
const FINGERS = 12;
const W = QR * DOT + 2 * EDGE + 1;
const PAPER = FINGERS + QR * DOT + 2 * EDGE;

let shown = '';
const ink = palette(BRAND, true);
const back = h('canvas', { className: 'bricks' });

/** Él, el papel y el código, en un solo lienzo. */
function poster(url: string) {
  const c = h('canvas', { className: 'poster', width: W, height: THIEF.ledge + PAPER });
  c.setAttribute('role', 'img');
  c.setAttribute('aria-label', t.phoneCode);
  const image = new ImageData(c.width, c.height);
  const px = new Uint32Array(image.data.buffer);
  const at = (x: number, y: number, tone: number) => tone >= 0 && x >= 0 && x < W && y >= 0 && y < c.height && (px[y * W + x] = ink[tone]);

  const body = thief(LAMP, { mood: 'happy', x: 0, y: 0.5, shut: 0 });
  for (let y = 0; y < THIEF.ledge; y++) for (let x = 0; x < THIEF.w; x++) at(x, y, body[y * THIEF.w + x]);

  const on = qr(url);
  for (let y = 0; y < PAPER; y++) {
    for (let x = 0; x < W; x++) {
      // El borde de abajo está arrancado; los demás, cortados.
      if (y >= PAPER - 1 - Math.floor(hash(x >> 1, 3) * 3 + hash(x, 4) * 1.6)) continue;
      const col = Math.floor((x - EDGE) / DOT);
      const row = Math.floor((y - FINGERS - EDGE) / DOT);
      const dark = col >= 0 && row >= 0 && col < QR && row < QR && on(col, row);
      at(x, THIEF.ledge + y, dark ? 0 : 5);
    }
  }
  const held = hands(LAMP);
  const finger = (x: number, y: number) => (x >= 0 && y >= 0 && y < GRIP.h ? held[y * THIEF.w + x] : -1);
  for (let y = 0; y < GRIP.h; y++) {
    for (let x = 0; x < THIEF.w; x++) {
      const tone = finger(x, y);
      if (tone >= 0) at(x, GRIP.y + y, tone);
      // Su sombra en el papel.
      else if (GRIP.y + y >= THIEF.ledge && finger(x - 1, y - 1) >= 0) at(x, GRIP.y + y, 4);
    }
  }
  c.getContext('2d')!.putImageData(image, 0, 0);
  return c;
}

/** A píxeles enteros de pantalla: a medias, una cámara lo leería peor. */
function fit() {
  const box = $('phone');
  const view = $('view-phone');
  if (view.hidden) return;
  const s = devicePixelRatio;
  // Cuando el texto cabe al lado, entero y sin desplazarse. Si no, va debajo y manda el ancho.
  const beside = getComputedStyle(box).gridTemplateColumns.includes(' ');
  const most = beside ? Math.max(1.9 * s, ((view.clientHeight - 92) * s) / (THIEF.ledge + PAPER)) : ((box.clientWidth - 40) * s) / W;
  const unit = Math.max(1, Math.floor(Math.min(most, 2.7 * s)));
  box.style.setProperty('--u', `${unit / s}px`);
  brick(unit, s);
}

/** Un trozo de la misma pared, desmoronado por los cuatro lados. */
function brick(unit: number, s: number) {
  const box = $('phone').getBoundingClientRect();
  const him = $('phone').querySelector('.poster')?.getBoundingClientRect();
  const w = Math.ceil((box.width * s) / unit);
  const tall = Math.ceil((box.height * s) / unit);
  const x0 = him ? ((him.left + him.width / 2 - box.left) * s) / unit : -99;
  const y0 = him ? ((him.top - box.top) * s) / unit + 44 : -99;
  const n = wall(w, tall, x0, y0, 58);
  const image = new ImageData(w, tall);
  const px = new Uint32Array(image.data.buffer);
  for (let y = 0, i = 0; y < tall; y++) {
    for (let x = 0; x < w; x++, i++) {
      const [edge, along] = [[x, y], [w - 1 - x, y + 90], [y, x + 180], [tall - 1 - y, x + 270]].reduce((a, b) => (b[0] < a[0] ? b : a));
      const bite = hash(along >> 2, 61) * 2.5 + hash(along >> 4, 62) * 2.5;
      if ((edge - bite) / 3 + 0.4 > bayer(x, y)) px[i] = ink[plaster(n[i], x, y)];
    }
  }
  back.width = w;
  back.height = tall;
  back.style.width = `${(w * unit) / s}px`;
  back.getContext('2d')!.putImageData(image, 0, 0);
}

export function renderPhone(s: PhoneState) {
  $('phone-tab').toggleAttribute('data-on', s.on);
  if ($('view-phone').hidden) return;
  const key = JSON.stringify([s, t.phoneTitle, settings.phone]);
  if (key === shown) return;
  shown = key;

  const always = h('input', { type: 'checkbox', className: 'switch', checked: settings.phone });
  always.setAttribute('role', 'switch');
  always.onchange = () => save({ phone: always.checked });
  const words = s.url
    ? [
        h('p', {}, t.phoneHow),
        h('p', { className: 'state' }, s.inside ? t.phoneInside : t.phoneWaiting),
        !s.inside && h('p', { className: 'small' }, t.phoneTrouble),
        h('label', { className: 'set' }, h('span', {}, t.phoneAlways, h('small', {}, t.phoneAlwaysNote)), always),
        h('div', { className: 'both' }, act(t.phoneOff, api.phoneClose), act(t.phoneRenew, api.phoneRenew)),
        h('p', { className: 'small' }, t.phoneRenewNote),
      ]
    : s.on
      ? [h('p', {}, t.phoneNoNetwork), act(t.retry, openPhone)]
      : [h('p', {}, t.phoneIsOff), act(t.phoneTurnOn, openPhone)];
  $('phone').replaceChildren(back, ...(s.url ? [poster(s.url)] : []), h('div', { className: 'told' }, h('h2', {}, t.phoneTitle), ...words.filter((w) => w !== false)));
  $('phone').dataset.empty = String(!s.url);
  fit();
  // En una ventana estrecha queda debajo de todo.
  if (innerWidth < 820 && fresh) $('view-phone').scrollIntoView();
  fresh = false;
}

/** Acaba de entrar en la pestaña. */
let fresh = false;
export async function openPhone() {
  fresh = true;
  await api.phoneOpen();
  shown = '';
  renderPhone(await api.phone());
}

export function mountPhone() {
  paint($('phone'), BRAND);
  new ResizeObserver(fit).observe($('view-phone'));
  // Al volver a la ventana, por si entretanto ha cambiado la wifi.
  addEventListener('focus', () => $('view-phone').hidden || api.phone().then(renderPhone, () => {}));
}
