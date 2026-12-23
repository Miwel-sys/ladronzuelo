import { api, type HistoryEntry } from './api';
import { BRAND, dress, paint } from './art';
import { robberies } from './scene';
import { $, h, icon, iconAct, size, toast } from './util';

let entries: HistoryEntry[] = [];
let reuse: (url: string) => void;
const search = $<HTMLInputElement>('search');

function day(ms: number): string {
  const d = new Date(ms);
  const midnight = new Date().setHours(0, 0, 0, 0);
  if (ms >= midnight) return 'Hoy';
  if (ms >= midnight - 864e5) return 'Ayer';
  const month = d.toLocaleDateString('es', { month: 'long', year: 'numeric' });
  return month[0].toUpperCase() + month.slice(1);
}

function tile(e: HistoryEntry) {
  const img = h('img', { alt: '', loading: 'lazy', decoding: 'async' });
  const file = e.file;
  const shot = h('button', { type: 'button', className: 'shot', disabled: !file, title: file ? 'Abrir' : '' }, img, icon('play'));
  shot.setAttribute('aria-label', `Abrir: ${e.title}`);
  shot.onclick = () => file && api.play(file).catch(toast);
  const el = h(
    'li',
    { className: 'tile tint' },
    shot,
    h('p', { className: 'name', title: e.title }, e.title),
    h('p', { className: 'note' }, [e.format.toUpperCase(), size(e.bytes)].filter(Boolean).join(', ')),
    h(
      'div',
      { className: 'acts' },
      file && iconAct('folder', 'Ver en la carpeta', () => api.reveal(file), e.title),
      iconAct('retake', 'Volver a usar el enlace', () => reuse(e.url), e.title),
      iconAct('close', 'Quitar del historial', async () => renderHistory(await api.forget(e.id)), e.title),
    ),
  );
  paint(el, BRAND);
  return { el, wear: () => dress(el, img, e.thumbnail) };
}

/** Las fotos se piden cuando la tarjeta va a verse, no las quinientas de golpe. */
const seen = new IntersectionObserver(
  (hits) => {
    for (const hit of hits) {
      if (!hit.isIntersecting) continue;
      seen.unobserve(hit.target);
      wear.get(hit.target)?.();
    }
  },
  { rootMargin: '300px' },
);
const wear = new WeakMap<Element, () => void>();

export function renderHistory(next = entries) {
  entries = next;
  robberies(entries.length);
  const q = search.value.trim().toLowerCase();
  const found = entries.filter((e) => !q || `${e.title} ${e.uploader ?? ''}`.toLowerCase().includes(q));
  const groups = Map.groupBy(found, (e) => day(e.completedAt));
  seen.disconnect();
  $('history').replaceChildren(
    ...[...groups].flatMap(([label, items]) => [
      h('h2', {}, label),
      h(
        'ul',
        { className: 'tiles' },
        ...items.map((e) => {
          const t = tile(e);
          wear.set(t.el, t.wear);
          seen.observe(t.el);
          return t.el;
        }),
      ),
    ]),
  );
  const empty = $('history-empty');
  empty.hidden = found.length > 0;
  empty.textContent = entries.length ? `Nada coincide con «${search.value.trim()}».` : 'Todavía no has descargado nada.';
  $('clear-history').hidden = search.hidden = !entries.length;
}

export function mountHistory(onReuse: (url: string) => void) {
  reuse = onReuse;
  search.oninput = () => renderHistory();
  // Vaciar pide un segundo clic. Los archivos no se tocan.
  const clear = $('clear-history');
  const calm = () => {
    delete clear.dataset.sure;
    clear.textContent = 'Vaciar';
  };
  clear.onblur = calm;
  clear.onclick = async () => {
    if (clear.dataset.sure) {
      calm();
      renderHistory(await api.clearHistory());
    } else {
      clear.dataset.sure = '1';
      clear.textContent = '¿Seguro? Los archivos se quedan';
    }
  };
}
