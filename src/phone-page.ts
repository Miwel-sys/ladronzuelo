import type { Job } from './api';
import { BRAND, paint, usable } from './art';
import { speak, t, type Lang } from './i18n';
import { progress } from './queue';
import { dye, mood, mountScene, say, stage } from './scene';
import { hand, mountSprites } from './sprites';
import { $, act, h, icon, toast } from './util';

/**
 * Lo que ve el móvil. Es otra página: no hay ventana ni Tauri debajo, solo `phone.rs` al otro
 * lado de la wifi. Las direcciones son relativas porque delante va la llave.
 */
type Loot = Pick<Job, 'id' | 'title' | 'format' | 'status' | 'stage' | 'percent' | 'total' | 'speed' | 'eta' | 'bytes' | 'isLive' | 'error'> & {
  photo: boolean;
  /** El fichero está en el ordenador, esperando a que se lo lleven. */
  ready: boolean;
};

const APPLE = /iPhone|iPad|iPod/.test(navigator.userAgent) || (navigator.platform === 'MacIntel' && navigator.maxTouchPoints > 1);
const form = $<HTMLFormElement>('form');
const url = $<HTMLInputElement>('url');

const calm = () => matchMedia('(prefers-reduced-motion: reduce)').matches;

/** Compartir desde otra aplicación suele copiar el enlace con texto alrededor. */
const linkIn = (text: string) => text.match(/https?:\/\/[^\s<>"']+/i)?.[0] ?? '';

async function call<T>(path: string, body?: object): Promise<T> {
  let r: Response;
  try {
    // Si el ordenador se duerme no contesta ni que no: sin límite, la página se quedaría esperando.
    const signal = AbortSignal.timeout?.(20000);
    r = await fetch(path, body ? { method: 'POST', body: JSON.stringify(body), signal } : { signal });
  } catch {
    throw t.noComputer;
  }
  if (r.status === 404) throw t.oldCode;
  if (r.status === 410) throw t.goneFromPc;
  const answer = await r.json();
  if (!r.ok) throw answer.error;
  return answer;
}

// ---------------------------------------------------------------- las tarjetas

interface Card {
  el: HTMLElement;
  update(j: Loot): void;
}
const cards = new Map<string, Card>();

function createCard(id: string): Card {
  const img = h('img', { alt: '' });
  const name = h('p', { className: 'name' });
  const note = h('p', { className: 'note' });
  const pct = h('span', { className: 'pct' });
  const drop = h('button', { type: 'button', className: 'tool' }, icon('close'));
  const run = h('div', { className: 'run' }, h('div', { className: 'pour' }), h('div', { className: 'info' }, h('div', { className: 'words' }, name, note), pct, drop));
  const el = h('li', { className: 'job tint' }, h('div', { className: 'shot' }, img), run, h('div', { className: 'pull' }, hand()));
  paint(el, BRAND);
  drop.onclick = () => send(`jobs/${id}/remove`);

  let dressed = false;
  let last = '';
  async function dress() {
    dressed = true;
    img.src = `jobs/${id}/photo`;
    const { h: hue, c } = await call<{ h: number; c: number }>(`jobs/${id}/colour`);
    const tint = usable(hue, c);
    paint(el, tint);
    // La pared, del color de lo último que se ha pedido.
    if ($('queue').firstElementChild === el) dye(tint, el);
  }

  const update = (j: Loot) => {
    if (el.dataset.status === 'running' && j.status === 'done') mood('happy', 2400);
    if (el.dataset.status === 'running' && j.status === 'error') mood('scared', 2400);
    if (j.photo && !dressed) dress().catch(() => {});
    name.textContent = j.title;
    note.textContent = j.status === 'done' && !j.ready ? t.goneFromPc : progress(j);
    const pouring = j.stage === 'download' && j.percent != null;
    const part = j.status === 'done' || (j.status === 'running' && j.stage === 'convert') ? 100 : (j.percent ?? 0);
    el.dataset.status = j.status;
    el.dataset.wait = String(j.status === 'running' && !pouring);
    el.style.setProperty('--p', (part / 100).toFixed(4));
    pct.textContent = pouring && j.status === 'running' ? t.percent(Math.floor(part)) : '';
    drop.setAttribute('aria-label', `${t.remove}: ${j.title}`);

    const now = `${j.status}|${j.ready}`;
    if (now === last) return;
    const arrived = j.ready && last;
    last = now;
    el.querySelector('.take')?.remove();
    if (j.ready) el.append(h('a', { className: 'go take', href: `jobs/${id}/file`, download: '' }, t.saveHere));
    if (arrived) el.querySelector('.take')!.scrollIntoView({ behavior: calm() ? 'auto' : 'smooth', block: 'nearest' });
    if (j.status === 'error' || j.status === 'paused') el.append(h('div', { className: 'take' }, act(j.status === 'error' ? t.retry : t.resume, () => send(`jobs/${id}/retry`))));
  };
  return { el, update };
}

function render(jobs: Loot[]) {
  const ids = new Set(jobs.map((j) => j.id));
  for (const [id, card] of cards) {
    if (ids.has(id)) continue;
    card.el.remove();
    cards.delete(id);
  }
  const list = $('queue');
  // Lo último que se pide, arriba.
  [...jobs].reverse().forEach((j, i) => {
    let card = cards.get(j.id);
    if (!card) cards.set(j.id, (card = createCard(j.id)));
    if (list.children[i] !== card.el) list.insertBefore(card.el, list.children[i] ?? null);
    card.update(j);
  });
  $('iphone').hidden = !APPLE || !jobs.some((j) => j.ready && j.format !== 'mp3');
}

// ---------------------------------------------------------------- hablar con el ordenador

function trouble(what = '') {
  const el = $('engines');
  if (el.textContent === what) return;
  el.hidden = !what;
  el.replaceChildren(...(what ? [h('p', {}, what)] : []));
  stage();
}

let next = 0;
let asking = false;
/** Pregunta cómo va todo, y vuelve a preguntar solo: más a menudo si hay algo bajando. */
async function look() {
  clearTimeout(next);
  if (asking || document.hidden) return;
  asking = true;
  let wait = 3000;
  try {
    const jobs = await call<Loot[]>('jobs');
    render(jobs);
    trouble();
    if (jobs.some((j) => /queued|running|retrying/.test(j.status))) wait = 700;
  } catch (e) {
    trouble(String(e));
  }
  asking = false;
  next = window.setTimeout(look, wait);
}

const send = (path: string, body = {}) => call(path, body).then(look, toast);

form.onsubmit = async (e) => {
  e.preventDefault();
  const link = linkIn(url.value);
  if (!link) {
    toast(t.needHttp);
    return url.focus();
  }
  const go = $<HTMLButtonElement>('go');
  go.disabled = true;
  try {
    await call('jobs', { url: link, format: new FormData(form).get('format') });
    url.value = '';
    $('drop').hidden = true;
    url.blur();
    mood('happy', 1600);
    await look();
    $('queue').firstElementChild?.scrollIntoView({ behavior: calm() ? 'auto' : 'smooth', block: 'nearest' });
  } catch (e) {
    mood('scared', 1600);
    toast(e);
  }
  go.disabled = false;
};
url.oninput = () => ($('drop').hidden = !url.value);
url.onpaste = (e) => {
  const link = linkIn(e.clipboardData?.getData('text') ?? '');
  if (!link) return;
  e.preventDefault();
  url.value = link;
  url.dispatchEvent(new Event('input'));
};
$('drop').onclick = () => {
  url.value = '';
  url.dispatchEvent(new Event('input'));
  url.focus();
};
document.addEventListener('visibilitychange', look);

speak(document.documentElement.lang as Lang);
mountSprites();
$('drop').append(icon('close'));
document.fonts.load('24px "Ladronzuelo"').finally(() => {
  say(...t.askLink);
  mountScene(url);
  dye(BRAND);
  look();
});
