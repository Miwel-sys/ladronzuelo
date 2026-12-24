import type { Board, Video } from './api';
import { t as text } from './i18n';
import { hand } from './sprites';
import { clock, h, seconds } from './util';

export interface Trim {
  el: HTMLElement;
  /** null cuando se queda el vídeo entero. */
  range(): { start: number | null; end: number | null };
}

/** Pone en `el` el fotograma de ese segundo, con `tall` px de alto y centrado en `wide`. */
export function showFrame(el: HTMLElement, b: Board, t: number, tall: number, wide: number) {
  const per = b.cols * b.rows;
  const n = Math.min(b.count - 1, Math.max(0, Math.floor(t * b.fps)));
  const sheet = Math.floor(n / per);
  const k = n - sheet * per;
  const inSheet = Math.min(per, b.count - sheet * per);
  const w = (tall * b.width) / b.height;
  el.style.width = `${wide}px`;
  el.style.height = `${tall}px`;
  el.style.backgroundImage = `url(${JSON.stringify(b.urls[sheet])})`;
  el.style.backgroundSize = `${Math.min(b.cols, inSheet) * w}px ${Math.ceil(inSheet / b.cols) * tall}px`;
  el.style.backgroundPosition = `${(wide - w) / 2 - (k % b.cols) * w}px ${-Math.floor(k / b.cols) * tall}px`;
}

export function createTrim(v: Video, scrub: (t: number | null, chapter: string) => void, changed: () => void): Trim {
  const total = v.duration!;
  const gap = Math.min(1, total / 4);
  let from = 0;
  let to = total;

  const frames = h('div', { className: 'frames' });
  const board = v.boards?.strip;
  if (board) {
    // Casi cuadrados: se pierden los lados y caben el doble de momentos.
    new ResizeObserver(([{ contentRect: { width, height } }]) => {
      const count = Math.round(width / height);
      const cells = Array.from({ length: count }, (_, i) => {
        const cell = h('i');
        showFrame(cell, board, ((i + 0.5) / count) * total, height, Math.min(width / count, (height * board.width) / board.height));
        return cell;
      });
      frames.replaceChildren(...cells);
    }).observe(frames);
  } else {
    frames.classList.add('ruler');
  }

  const marks = v.chapters.filter((c) => c.start > 0 && c.start < total);
  const ticks = marks.map((c) => {
    const tick = h('b', { title: c.title });
    tick.style.left = `${(c.start / total) * 100}%`;
    return tick;
  });
  const chapterAt = (t: number) => v.chapters.findLast((c) => c.start <= t + 0.5)?.title ?? '';

  const before = h('div', { className: 'cut' });
  const after = h('div', { className: 'cut end' });
  const holds = [text.clipStart, text.clipEnd].map((name, i) => {
    const el = h('div', { className: `hold ${i ? 'end' : ''}`, tabIndex: 0 }, hand());
    el.setAttribute('role', 'slider');
    el.setAttribute('aria-label', name);
    el.setAttribute('aria-valuemin', '0');
    el.setAttribute('aria-valuemax', String(Math.round(total)));
    return el;
  });
  const strip = h('div', { className: 'strip' }, frames, ...ticks, before, after, ...holds);

  const inputs = [text.from, text.to].map((label) => {
    const el = h('input', { type: 'text', className: 'time', spellcheck: false });
    el.setAttribute('aria-label', label);
    return el;
  });
  const said = h('output');
  const el = h('div', { className: 'trim' }, strip, h('div', { className: 'times' }, inputs[0], said, inputs[1]));

  function draw() {
    const a = from / total;
    const b = to / total;
    before.style.width = `${a * 100}%`;
    after.style.width = `${(1 - b) * 100}%`;
    holds[0].style.left = `${a * 100}%`;
    holds[1].style.left = `${b * 100}%`;
    [from, to].forEach((t, i) => {
      inputs[i].value = clock(t);
      holds[i].setAttribute('aria-valuenow', String(Math.round(t)));
      holds[i].setAttribute('aria-valuetext', clock(t));
    });
    const whole = from <= 0 && to >= total;
    said.textContent = whole ? text.dragToTrim : text.taking(clock(to - from));
    el.classList.toggle('whole', whole);
    changed();
  }

  function move(which: number, t: number) {
    if (which === 0) from = Math.min(Math.max(0, t), to - gap);
    else to = Math.max(Math.min(total, t), from + gap);
    draw();
    const now = which === 0 ? from : to;
    scrub(now, chapterAt(which === 0 ? now : now - 1));
  }

  let held = -1;
  const timeAt = (e: PointerEvent) => {
    const r = strip.getBoundingClientRect();
    const t = ((e.clientX - r.left) / r.width) * total;
    // Cerca de un capítulo se pega a él.
    const near = (7 / r.width) * total;
    return marks.find((c) => Math.abs(c.start - t) < near)?.start ?? Math.round(t);
  };
  strip.onpointerdown = (e) => {
    if (e.button) return;
    e.preventDefault();
    const t = timeAt(e);
    held = Math.abs(t - from) <= Math.abs(t - to) ? 0 : 1;
    strip.setPointerCapture(e.pointerId);
    holds[held].focus({ preventScroll: true });
    move(held, t);
  };
  strip.onpointermove = (e) => {
    if (held >= 0) move(held, timeAt(e));
  };
  strip.onpointerup = strip.onpointercancel = () => {
    held = -1;
    scrub(null, '');
  };
  holds.forEach((hold, i) => {
    hold.onkeydown = (e) => {
      const step = { ArrowLeft: -1, ArrowDown: -1, ArrowRight: 1, ArrowUp: 1, PageDown: -30, PageUp: 30 }[e.key];
      const jump = { Home: i ? from + gap : 0, End: i ? total : to - gap }[e.key];
      if (step == null && jump == null) return;
      e.preventDefault();
      move(i, jump ?? (i ? to : from) + step! * (e.shiftKey ? 10 : 1));
    };
    hold.onblur = () => scrub(null, '');
  });
  inputs.forEach((input, i) => {
    input.onfocus = () => input.select();
    input.onchange = () => {
      const t = seconds(input.value);
      if (Number.isNaN(t)) draw();
      else move(i, t);
      scrub(null, '');
    };
    input.onkeydown = (e) => {
      // Intro aplica el tiempo; no debe lanzar la descarga.
      if (e.key === 'Enter') {
        e.preventDefault();
        input.blur();
      }
    };
  });
  draw();

  return { el, range: () => ({ start: from > 0 ? Math.round(from) : null, end: to < total ? Math.round(to) : null }) };
}
