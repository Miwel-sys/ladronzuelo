import { lang } from './i18n';
import { grid, type Icon } from './icons';

type Child = Node | string | null | undefined | false;

/** Crea un elemento. El texto entra siempre como texto, nunca como HTML. */
export function h<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  props: Partial<Omit<HTMLElementTagNameMap[K], 'children' | 'style'>> = {},
  ...children: Child[]
): HTMLElementTagNameMap[K] {
  const el = Object.assign(document.createElement(tag), props);
  el.append(...children.filter((c): c is Node | string => Boolean(c)));
  return el;
}

export const $ = <T extends HTMLElement = HTMLElement>(id: string) => document.getElementById(id) as T;

export function icon(name: Icon) {
  const box = h('span', { className: 'icon' });
  box.innerHTML = `<svg viewBox="0 0 12 12" shape-rendering="crispEdges" aria-hidden="true"><path d="${grid(name)}"/></svg>`;
  return box;
}

export function size(bytes: number | null | undefined): string {
  if (!bytes) return '';
  const mb = bytes / 1e6;
  if (mb >= 1000) return `${(mb / 1000).toLocaleString(lang, { maximumFractionDigits: mb < 1e4 ? 1 : 0 })} GB`;
  return `${mb.toLocaleString(lang, { maximumFractionDigits: mb < 10 ? 1 : 0 })} MB`;
}

export function clock(total: number | null): string {
  if (total == null) return '';
  const s = Math.round(total);
  const pad = (n: number) => String(n).padStart(2, '0');
  const hours = Math.floor(s / 3600);
  const minutes = Math.floor((s % 3600) / 60);
  return hours ? `${hours}:${pad(minutes)}:${pad(s % 60)}` : `${minutes}:${pad(s % 60)}`;
}

/** "1:30", "90" o "1:02:03" a segundos. NaN si no se entiende. */
export function seconds(text: string): number {
  const t = text.trim();
  if (!/^\d+(:\d{1,2}){0,2}$/.test(t)) return NaN;
  return t.split(':').reduce((acc, n) => acc * 60 + Number(n), 0);
}

export const isLink = (t: string) => /^https?:\/\/\S+$/i.test(t);

/** Cambia el DOM dejando que el navegador anime de dónde viene cada cosa. */
export function morph(change: () => void | Promise<void>): { changed: Promise<void>; finished: Promise<void> } {
  const still = matchMedia('(prefers-reduced-motion: reduce)').matches || document.hidden;
  if (still || !document.startViewTransition) {
    const changed = Promise.resolve(change());
    return { changed, finished: changed };
  }
  const t = document.startViewTransition(change);
  t.ready.catch(() => {});
  return { changed: t.updateCallbackDone, finished: t.finished.catch(() => {}) };
}

let timer = 0;
export function toast(message: unknown) {
  const el = $('toast');
  el.textContent = String(message);
  el.hidden = false;
  clearTimeout(timer);
  timer = window.setTimeout(() => (el.hidden = true), 5000);
}

type Run = () => unknown;
const guard = (run: Run) => async () => {
  try {
    await run();
  } catch (e) {
    toast(e);
  }
};

export const act = (label: string, run: Run) => h('button', { type: 'button', onclick: guard(run) }, label);

/** Botón con icono. `about` da contexto a los lectores de pantalla. */
export function iconAct(name: Icon, label: string, run: Run, about = '') {
  const b = h('button', { type: 'button', className: 'tool', title: label, onclick: guard(run) }, icon(name));
  b.setAttribute('aria-label', about ? `${label}: ${about}` : label);
  return b;
}
