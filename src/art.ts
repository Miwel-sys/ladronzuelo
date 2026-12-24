import { convertFileSrc } from '@tauri-apps/api/core';
import { api } from './api';
import type { Tint } from './pixel';

/** El de la casa, para cuando aún no se ha robado ninguno: óxido de farola. */
export const BRAND: Tint = { h: 72, c: 0.115, l: 0.72 };

/** Lleva el color de una foto a un punto que funcione como fondo con tinta negra encima. */
export function usable(h: number, c: number): Tint {
  // Los amarillos solo parecen amarillos con mucha luz; los demás tonos, no.
  const yellow = Math.exp(-(((h - 97) / 26) ** 2));
  const cyan = h > 175 && h < 235 ? 0.02 : 0;
  return { h, c: c < 0.02 ? 0.012 : Math.min(0.05 + c * 0.95, 0.15 - cyan), l: 0.755 + 0.09 * yellow };
}

const known = new Map<string, Promise<{ src: string; tint: Tint } | null>>();

export function art(url: string | null) {
  if (!url) return Promise.resolve(null);
  let found = known.get(url);
  if (!found) {
    found = api.art(url).then(
      (a) => ({ src: convertFileSrc(a.file), tint: usable(a.h, a.c) }),
      () => null,
    );
    known.set(url, found);
  }
  return found;
}

export function paint(el: HTMLElement, t: Tint) {
  el.style.setProperty('--h', t.h.toFixed(1));
  el.style.setProperty('--c', t.c.toFixed(3));
  el.style.setProperty('--l', t.l.toFixed(3));
}

/** Foto y color de una tarjeta. Si la copia falla, se prueba con la original. */
export async function dress(card: HTMLElement, img: HTMLImageElement, url: string | null) {
  const a = await art(url);
  if (a) paint(card, a.tint);
  const src = a?.src ?? url;
  if (src) img.src = src;
}
