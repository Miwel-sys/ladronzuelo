import { api, type Job } from './api';
import { BRAND, dress, paint } from './art';
import { mood } from './scene';
import { drawSack, hand } from './sprites';
import { $, clock, h, icon, iconAct, morph, size } from './util';

interface Card {
  el: HTMLElement;
  /** Nombre fijo con el que el navegador la sigue de un sitio a otro. */
  name: string;
  shot: HTMLElement;
  update(j: Job): void;
}

const cards = new Map<string, Card>();
let count = 0;
let moving = 0;
let waiting: ((el: HTMLElement | null) => void) | null = null;

/** La foto de la próxima tarjeta nueva, para que aterrice en ella la del panel. */
export const cardArrives = () =>
  new Promise<HTMLElement | null>((resolve) => {
    waiting = resolve;
    setTimeout(() => {
      if (waiting === resolve) waiting = null;
      resolve(null);
    }, 600);
  });

/** Cambia la lista haciendo que cada tarjeta a la vista se deslice a su sitio nuevo. */
export function slide(change: () => void | Promise<void>) {
  const name = () => {
    // Las que asoman a medias no: durante el paso se pintarían encima del pie.
    const box = $('view-queue').getBoundingClientRect();
    for (const { el, name } of cards.values()) {
      const { top, bottom } = el.getBoundingClientRect();
      el.style.viewTransitionName = top >= box.top && bottom <= box.bottom ? name : '';
    }
  };
  moving++;
  name();
  const step = morph(async () => {
    await change();
    name();
  });
  step.finished.then(() => {
    if (!--moving) for (const { el } of cards.values()) el.style.viewTransitionName = '';
  });
  return step;
}

export let showQueue: () => void = () => {};
export const onShowQueue = (run: () => void) => (showQueue = run);

function say(j: Job): string {
  switch (j.status) {
    case 'queued':
      return 'En espera';
    case 'paused':
      return 'En pausa';
    case 'retrying':
      return `Se ha cortado. Reintentando en unos segundos`;
    case 'error':
      return j.error ?? 'Ha fallado';
    case 'done':
      return [j.existed ? 'Ya estaba en la carpeta' : '', j.format === 'mp3' ? 'MP3' : 'MP4', size(j.bytes)].filter(Boolean).join(', ');
  }
  if (j.stage === 'read') return 'Abriendo la puerta';
  if (j.stage === 'convert') return j.format === 'mp3' ? 'Convirtiendo a MP3' : 'Uniendo vídeo y audio';
  if (j.isLive) return `Grabando el directo, ${size(j.downloaded) || '0 MB'}`;
  return (
    [j.speed && `${size(j.speed)}/s`, j.eta != null && `quedan ${clock(j.eta)}`, size(j.total) && `de ${size(j.total)}`].filter(Boolean).join(', ') || 'Descargando'
  );
}

function createCard(first: Job): Card {
  const img = h('img', { alt: '' });
  const shot = h('button', { type: 'button', className: 'shot', disabled: true }, img, icon('play'));
  const name = h('p', { className: 'name' });
  const note = h('p', { className: 'note' });
  const pct = h('span', { className: 'pct' });
  const acts = h('div', { className: 'acts' });
  const run = h('div', { className: 'run' }, h('div', { className: 'pour' }), h('div', { className: 'info' }, h('div', { className: 'words' }, name, note), pct, acts));
  const el = h('li', { className: 'job tint' }, shot, run, h('div', { className: 'pull' }, hand()));
  paint(el, BRAND);
  let thumb: string | null | undefined;
  let shape = '';

  const update = (j: Job) => {
    // Él también se entera.
    if (el.dataset.status === 'running' && j.status === 'done') mood('happy', 2400);
    if (el.dataset.status === 'running' && j.status === 'error') mood('scared', 2400);
    if (j.thumbnail !== thumb) {
      thumb = j.thumbnail;
      dress(el, img, thumb);
    }
    name.textContent = name.title = j.title;
    note.textContent = say(j);
    note.title = j.status === 'error' ? (j.error ?? '') : '';

    const pouring = j.stage === 'download' && j.percent != null;
    const part = j.status === 'done' || (j.status === 'running' && j.stage === 'convert') ? 100 : (j.percent ?? 0);
    el.dataset.status = j.status;
    el.dataset.wait = String(j.status === 'running' && !pouring);
    el.style.setProperty('--p', (part / 100).toFixed(4));
    pct.textContent = pouring && (j.status === 'running' || j.status === 'paused') ? `${Math.floor(part)} %` : '';

    const now = `${j.status}|${j.file}|${j.title}`;
    if (now === shape) return;
    shape = now;
    const file = j.status === 'done' ? j.file : null;
    shot.disabled = !file;
    shot.title = file ? 'Abrir' : '';
    shot.setAttribute('aria-label', file ? `Abrir: ${j.title}` : '');
    shot.onclick = () => file && api.play(file).catch((e) => (note.textContent = String(e)));
    const buttons = [
      file && iconAct('folder', 'Ver en la carpeta', () => api.reveal(file), j.title),
      ['running', 'queued', 'retrying'].includes(j.status) && iconAct('pause', 'Pausar', () => api.pause(j.id), j.title),
      j.status === 'paused' && iconAct('play', 'Seguir', () => api.resume(j.id), j.title),
      j.status === 'error' && iconAct('again', 'Reintentar', () => api.resume(j.id), j.title),
      iconAct('close', 'Quitar de la lista', () => api.remove(j.id), j.title),
    ];
    acts.replaceChildren(...buttons.filter((b): b is HTMLButtonElement => Boolean(b)));
  };
  update(first);
  return { el, name: `card-${++count}`, shot, update };
}

export function renderQueue(jobs: Job[]) {
  const same = jobs.length === cards.size && jobs.every((j) => cards.has(j.id));
  // Si la foto ya viene volando, el cambio va dentro de su propia animación.
  if (same || waiting || !cards.size || $('view-queue').hidden) draw(jobs);
  else slide(() => draw(jobs));
}

function draw(jobs: Job[]) {
  const ids = new Set(jobs.map((j) => j.id));
  for (const [id, card] of cards) {
    if (ids.has(id)) continue;
    card.el.remove();
    cards.delete(id);
  }
  const list = $('queue');
  // Lo último que se añade, arriba.
  [...jobs].reverse().forEach((j, i) => {
    let card = cards.get(j.id);
    if (card) {
      card.update(j);
    } else {
      cards.set(j.id, (card = createCard(j)));
      waiting?.(card.shot);
      waiting = null;
    }
    if (list.children[i] !== card.el) list.insertBefore(card.el, list.children[i] ?? null);
  });
  $('queue-empty').hidden = jobs.length > 0;
  $('clear-done').hidden = !jobs.some((j) => j.status === 'done');
}

export const updateJob = (j: Job) => cards.get(j.id)?.update(j);

export function mountQueue() {
  drawSack();
  // La polilla sale del saco cada vez que se queda vacío.
  $('queue-empty').append(h('div', { className: 'sack' }, h('i', { className: 'moth' })), h('h2', {}, 'El saco está vacío'), h('p', {}, 'Lo que descargues irá cayendo aquí.'));
}
