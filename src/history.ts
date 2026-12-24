import { api, type HistoryEntry } from './api';
import { BRAND, dress, paint } from './art';
import { lang, t } from './i18n';
import { robberies } from './scene';
import { $, h, icon, iconAct, size, toast } from './util';

let entries: HistoryEntry[] = [];
let reuse: (url: string) => void;
const search = $<HTMLInputElement>('search');

function day(ms: number): string {
  const d = new Date(ms);
  const midnight = new Date().setHours(0, 0, 0, 0);
  if (ms >= midnight) return t.today;
  if (ms >= midnight - 864e5) return t.yesterday;
  const month = d.toLocaleDateString(lang, { month: 'long', year: 'numeric' });
  return month[0].toUpperCase() + month.slice(1);
}

function tile(e: HistoryEntry) {
  const img = h('img', { alt: '', loading: 'lazy', decoding: 'async' });
  const file = e.file;
  const shot = h('button', { type: 'button', className: 'shot', disabled: !file, title: file ? t.open : '' }, img, icon('play'));
  shot.setAttribute('aria-label', `${t.open}: ${e.title}`);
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
      file && iconAct('folder', t.showInFolder, () => api.reveal(file), e.title),
      iconAct('retake', t.reuse, () => reuse(e.url), e.title),
      iconAct('close', t.forget, async () => renderHistory(await api.forget(e.id)), e.title),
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
          const made = tile(e);
          wear.set(made.el, made.wear);
          seen.observe(made.el);
          return made.el;
        }),
      ),
    ]),
  );
  const empty = $('history-empty');
  empty.hidden = found.length > 0;
  empty.textContent = entries.length ? t.noMatch(search.value.trim()) : t.nothingYet;
  $('clear-history').hidden = search.hidden = !entries.length;
}

export function mountHistory(onReuse: (url: string) => void) {
  reuse = onReuse;
  search.oninput = () => renderHistory();
  // Vaciar pide un segundo clic. Los archivos no se tocan.
  const clear = $('clear-history');
  const calm = () => {
    delete clear.dataset.sure;
    clear.textContent = t.empty;
  };
  clear.onblur = calm;
  clear.onclick = async () => {
    if (clear.dataset.sure) {
      calm();
      renderHistory(await api.clearHistory());
    } else {
      clear.dataset.sure = '1';
      clear.textContent = t.sure;
    }
  };
}
