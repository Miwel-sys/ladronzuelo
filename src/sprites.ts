import { BRAND } from './art';
import { HAND, MOTH, SACK, bayer, hand as grip, hash, palette, sack, type Tones } from './pixel';
import { h } from './util';

/**
 * Lo que está dibujado en píxeles fuera de la escena: manos, saco, ojos y tramas.
 * Se pinta al arrancar a la escala exacta de la pantalla y llega al CSS como variables,
 * para que un píxel del dibujo sean siempre los mismos píxeles de verdad.
 */
const root = document.documentElement;
const bare = palette(BRAND, true);
const BLACK = 0xff000000;

/** Una imagen de `w` por `h` píxeles gordos. `ink` devuelve el color de cada uno, o 0. */
function picture(w: number, h: number, zoom: number, ink: (x: number, y: number) => number): string {
  const c = document.createElement('canvas');
  c.width = w * zoom;
  c.height = h * zoom;
  const image = new ImageData(c.width, c.height);
  const px = new Uint32Array(image.data.buffer);
  for (let y = 0; y < c.height; y++) for (let x = 0; x < c.width; x++) px[y * c.width + x] = ink(Math.floor(x / zoom), Math.floor(y / zoom));
  c.getContext('2d')!.putImageData(image, 0, 0);
  return `url(${c.toDataURL()})`;
}
const drawn = (t: number) => (t < 0 ? 0 : bare[t]);
const letters = (rows: string[]) => (x: number, y: number) => (rows[y][x] === '.' ? 0 : bare[Number(rows[y][x])]);

const EYE = [
  ['.....2222222.....', '...22555555522...', '..2555566655552..', '.255556600665552.', '25555660500665552', '.255556000065552.', '..2555566655552..', '...22555555522...', '.....2222222.....'],
  ['.................', '.................', '.................', '4...............4', '.44...........44.', '...444.....444...', '..4...44444...4..', '.4.....4.4.....4.', '.................'],
];

/** Los pinta todos. Hay que repetirlo si la ventana cambia de pantalla. */
function render() {
  const s = devicePixelRatio;
  // El píxel fino: letras, iconos y manos. Entre 1,5 y 2 px, pero entero en pantalla.
  const f = Math.max(1, Math.round(1.7 * s));
  const set = (name: string, value: string) => root.style.setProperty(name, value);
  set('--d', `${1 / s}px`);
  set('--f', `${f / s}px`);

  const hands: Tones[] = [-1, 0, 1, 2, 3].map((up) => grip(up));
  set('--hand', picture(HAND.w * 5, HAND.h, f, (x, y) => drawn(hands[Math.floor(x / HAND.w)][y * HAND.w + (x % HAND.w)])));
  set('--eye', picture(17, 18, f * 2, (x, y) => letters(EYE[y < 9 ? 0 : 1])(x, y % 9)));
  set('--moth', picture(22, 8, f, (x, y) => letters(MOTH[x < 11 ? 0 : 1])(x % 11, y)));

  // Tramas: máscaras de Bayer que se van vaciando.
  set('--fade', picture(16, 4, f, (x, y) => (bayer(x, y) > (x + 0.5) / 16 ? BLACK : 0)));
  set('--fall', picture(4, 12, f, (x, y) => (bayer(x, y) > (y + 0.5) / 12 ? BLACK : 0)));
  set('--veil', picture(4, 4, f, (x, y) => (bayer(x, y) > 0.24 ? BLACK : 0)));
  for (let k = 1; k < 8; k++) set(`--mesh-${k}`, picture(4, 4, f * 2, (x, y) => (bayer(x, y) < k / 8 ? BLACK : 0)));
  // Un trazo hecho a navaja, para subrayar.
  set('--scratch', picture(64, 4, f, (x, y) => {
    const line = 1 + Math.round(Math.sin(x * 0.11) * 0.7 + (hash(x >> 2, 3) - 0.5));
    return (y === line || (y === line + 1 && hash(x >> 1, 5) > 0.35)) && hash(x, 9) > 0.05 ? BLACK : 0;
  }));
  // Mordiscos en los bordes de lo que va pintado a brocha.
  const bite = (y: number, seed: number) => Math.floor(hash(y >> 1, seed) * 3 + hash(y, seed + 1) * 2.4);
  set('--torn-a', picture(8, 48, f, (x, y) => (x >= bite(y, 11) ? BLACK : 0)));
  set('--torn-b', picture(8, 48, f, (x, y) => (7 - x >= bite(y, 17) ? BLACK : 0)));
}

/** El saco pesa más y solo se ve con la cola vacía: se dibuja cuando hace falta. */
export function drawSack() {
  const tones = sack();
  const zoom = Math.max(1, Math.round(1.7 * devicePixelRatio));
  root.style.setProperty('--sack', picture(SACK.w, SACK.h, zoom, (x, y) => drawn(tones[y * SACK.w + x])));
}

export function mountSprites() {
  render();
  const watch = () =>
    matchMedia(`(resolution: ${devicePixelRatio}dppx)`).addEventListener('change', () => (render(), root.style.getPropertyValue('--sack') && drawSack(), watch()), { once: true });
  watch();
}

/** Una mano suelta: arrastra el color, tamborilea al esperar y sujeta los recortes. */
export const hand = () => h('span', { className: 'hand' });
