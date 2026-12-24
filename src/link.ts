import { api, type Board, type Entry, type NewJob, type Peek, type Playlist, type Video } from './api';
import { BRAND, art } from './art';
import { t } from './i18n';
import { cardArrives, showQueue, slide } from './queue';
import { hotkeyWorks, save, settings } from './settings';
import { dye, mood, mountScene, police, say, stage } from './scene';
import { createTrim, showFrame, type Trim } from './trim';
import { $, act, clock, h, icon, isLink, morph, size, toast } from './util';

type State = 'empty' | 'reading' | 'video' | 'list' | 'error';

const pane = $('pane');
const form = $<HTMLFormElement>('form');
const url = $<HTMLInputElement>('url');
const quality = $('quality');

let info: Video | Playlist | null = null;
let early: Peek | null = null;
let trim: Trim | null = null;
let chosen = new Set<Entry>();
/** Cambia con cada enlace: lo que llegue de uno anterior se tira. */
let turn = 0;
let link = '';
let debounce = 0;
/** El último enlace del portapapeles ya ofrecido, para no insistir. */
let offered = '';

const state = () => pane.dataset.state as State;
function enter(next: State) {
  pane.dataset.state = next;
  stage();
}
const audio = () => form.querySelector<HTMLInputElement>('input[name=format]:checked')?.value === 'mp3';

// ---------------------------------------------------------------- vista del enlace

let picture: { shot: HTMLElement; img: HTMLImageElement; frame: HTMLElement; tag: HTMLElement; url: string | null };

function skeleton(text: string) {
  const img = h('img', { alt: '' });
  const frame = h('div', { className: 'frame', hidden: true });
  const tag = h('span', { className: 'tag', hidden: true });
  const shot = h('div', { className: 'shot' }, img, frame, tag);
  picture = { shot, img, frame, tag, url: null };
  $('catch').className = 'catch';
  // El sitio de la tira, para que nada salte cuando llegue.
  $('catch').replaceChildren(shot, h('div', { className: 'strip' }), h('div', { className: 'times' }));
  $('about').replaceChildren(h('h3', {}, text));
}

function showAbout(p: Peek, ...extra: (HTMLElement | false)[]) {
  $('about').replaceChildren(
    h('h3', { title: p.title ?? '' }, p.title ?? link),
    h('p', {}, p.uploader && h('span', {}, p.uploader), ...extra),
  );
}

async function showPicture(thumb: string | null, mine: number) {
  if (!thumb || picture.url === thumb) return;
  const first = !picture.url;
  picture.url = thumb;
  const a = await art(thumb);
  if (mine !== turn || picture.url !== thumb) return;
  const next = h('img', { alt: '', src: a?.src ?? thumb });
  await next.decode().catch(() => {});
  if (mine !== turn || picture.url !== thumb) return;
  picture.img.replaceWith(next);
  picture.img = next;
  next.classList.add('in');
  next.classList.toggle('tall', next.naturalHeight > next.naturalWidth);
  if (a && first) dye(a.tint, picture.shot);
}

/** El fotograma llena la foto; si es vertical, cabe entero. */
function preview(frame: HTMLElement, b: Board, t: number) {
  const { clientWidth: w, clientHeight: tall } = picture.shot;
  const need = b.width > b.height ? Math.max(tall, (w * b.height) / b.width) : tall;
  showFrame(frame, b, t, need, (need * b.width) / b.height);
}

function showVideo(v: Video, mine: number) {
  showAbout(v, v.inPlaylist && act(t.wholeList, () => read(link, true)));
  showPicture(v.thumbnail, mine);
  const { shot, frame, tag } = picture;
  const rest = v.isLive ? t.live : clock(v.duration);
  tag.textContent = rest;
  tag.hidden = !rest;
  $('catch').replaceChildren(shot);
  if (v.isLive || !v.duration || v.duration < 4) return;

  const scrub = v.boards?.scrub;
  trim = createTrim(
    v,
    (at, chapter) => {
      tag.textContent = at == null ? rest : [clock(at), chapter].filter(Boolean).join('  ');
      frame.hidden = at == null || !scrub;
      if (at != null && scrub) preview(frame, scrub, at);
    },
    renderGo,
  );
  $('catch').append(trim.el);
}

async function showList(p: Playlist) {
  const had = settings.skipDownloaded ? new Set((await api.history()).map((e) => e.url)) : new Set<string>();
  chosen = new Set(p.entries.filter((e) => e.item || !had.has(e.url)));
  const skipped = p.entries.length - chosen.size;
  const boxes = p.entries.map((entry) => {
    const box = h('input', { type: 'checkbox', checked: chosen.has(entry) });
    box.onchange = () => {
      if (box.checked) chosen.add(entry);
      else chosen.delete(entry);
      renderGo();
    };
    return { box, entry };
  });
  const all = (on: boolean) => () => {
    chosen = new Set(on ? p.entries : []);
    for (const { box } of boxes) box.checked = on;
    renderGo();
  };
  $('catch').className = 'catch list';
  $('catch').replaceChildren(
    h('div', { className: 'pick' }, h('span', {}, t.videos(p.entries.length) + (skipped ? t.owned(skipped) : '')), act(t.all, all(true)), act(t.none, all(false))),
    h('div', { className: 'entries' }, ...boxes.map(({ box, entry }) => h('label', {}, box, h('span', {}, entry.title), h('small', {}, clock(entry.duration))))),
  );
  showAbout({ title: p.title, uploader: p.uploader, thumbnail: null });
}

// ---------------------------------------------------------------- calidad y botón

interface Choice {
  value: string;
  label: string;
  note: string;
  bytes: number | null;
  res?: number;
}

function choices(): Choice[] {
  const video = info?.kind === 'video' ? info : null;
  if (audio()) {
    return ['320', '256', '192', '128'].map((k) => {
      const bytes = video?.duration ? Number(k) * 125 * video.duration : null;
      return { value: k, label: k, note: bytes ? size(bytes) : 'kbps', bytes };
    });
  }
  if (video?.formats.length) {
    const big = video.formats.filter((f) => f.name >= 360);
    return (big.length ? big : video.formats).slice(0, 6).map((f, i) => ({
      // La primera es «lo mejor que haya», también para los próximos vídeos.
      value: i ? String(f.name) : 'best',
      label: { 4320: '8K', 2160: '4K' }[f.name] ?? `${f.name}p`,
      note: size(f.bytes),
      bytes: f.bytes,
      res: f.res,
    }));
  }
  return [
    ['best', t.best],
    ['1080', '1080p'],
    ['720', '720p'],
    ['480', '480p'],
  ].map(([value, label]) => ({ value, label, note: '', bytes: null }));
}

let offers: Choice[] = [];
let picked: Choice;

function renderChoices() {
  offers = choices();
  const wanted = audio() ? settings.audioQuality : settings.videoQuality;
  // Si no llega a la calidad de siempre, la más alta que no la pase.
  const top = info?.kind === 'video' ? info.formats[0]?.name : 0;
  picked =
    offers.find((o) => o.value === wanted) ??
    (top && Number(wanted) >= top ? offers[0] : offers.find((o) => Number(o.value) <= Number(wanted))) ??
    offers[offers.length - 1];
  quality.replaceChildren(
    h('legend', { className: 'sr' }, audio() ? t.audioQuality : t.videoQuality),
    ...offers.map((o) => {
      const input = h('input', { type: 'radio', name: 'quality', value: o.value, checked: o === picked });
      input.onchange = () => {
        picked = o;
        renderGo();
        save(audio() ? { audioQuality: o.value } : { videoQuality: o.value }).catch(toast);
      };
      return h('label', {}, input, h('span', {}, h('b', {}, o.label), o.note && h('small', {}, o.note)));
    }),
  );
}

function renderGo() {
  const cut = trim?.range();
  const part = cut && (cut.start != null || cut.end != null);
  let bytes = picked?.bytes ?? null;
  if (part && bytes && info?.kind === 'video' && info.duration) {
    bytes *= ((cut.end ?? info.duration) - (cut.start ?? 0)) / info.duration;
  }
  const what = info?.kind === 'playlist' ? t.videos(chosen.size) : part ? t.clip : '';
  $('go-what').textContent = [what, size(bytes)].filter(Boolean).join(', ');
}

// ---------------------------------------------------------------- leer un enlace

export async function read(next: string, asList = false) {
  const mine = ++turn;
  clearTimeout(debounce);
  link = offered = next;
  info = early = null;
  trim = null;
  url.value = next;
  mood('busy');
  await morph(() => {
    skeleton(asList ? t.readingList : t.reading);
    renderChoices();
    renderGo();
    enter('reading');
  }).changed;
  if (mine !== turn) return;

  if (!asList) {
    api.peek(next).then(
      (p) => {
        if (!p || mine !== turn || info) return;
        early = p;
        showAbout(p);
        showPicture(p.thumbnail, mine);
        $('catch').querySelector('.times')?.replaceChildren(h('output', {}, t.readingQuality));
      },
      () => {},
    );
  }
  try {
    const result = await api.readLink(next, asList);
    if (mine !== turn) return;
    info = result;
    if (result.kind === 'video') {
      enter('video');
      showVideo(result, mine);
    } else {
      const cover = result.entries.find((e) => e.thumbnail)?.thumbnail ?? null;
      await showList(result);
      if (mine !== turn) return;
      enter('list');
      art(cover).then((a) => a && mine === turn && dye(a.tint, $('catch')));
    }
    renderChoices();
    renderGo();
    mood('sly');
    mood('happy', 1500);
  } catch (e) {
    if (mine !== turn) return;
    mood('scared');
    morph(() => {
      say(...t.caught);
      $('hint').replaceChildren(h('p', {}, String(e)), act(t.tryAgain, () => read(next, asList)));
      enter('error');
      police();
    });
  }
}

function hint() {
  $('hint').replaceChildren(
    h('p', {}, t.anySite),
    ...(settings.hotkey && hotkeyWorks ? [h('p', {}, h('kbd', {}, 'Ctrl'), ' ', h('kbd', {}, t.shift), ' ', h('kbd', {}, 'D'), t.hotkeyHint)] : []),
  );
}

/** Deja el panel como al empezar. No anima: lo envuelve quien lo llama. */
function clean() {
  turn++;
  clearTimeout(debounce);
  api.cancelRead().catch(() => {});
  info = early = null;
  trim = null;
  link = '';
  url.value = '';
  pane.scrollTop = 0;
  say(...t.askLink);
  hint();
  enter('empty');
  dye(BRAND);
  mood('sly');
}

// ---------------------------------------------------------------- descargar

function jobs(): NewJob[] | null {
  const common = {
    format: audio() ? 'mp3' : 'mp4',
    videoQuality: audio() ? settings.videoQuality : picked.value,
    res: audio() ? undefined : picked.res,
    audioQuality: audio() ? picked.value : settings.audioQuality,
  };
  if (info?.kind === 'playlist') {
    const list = info;
    return list.entries.flatMap((e, i) =>
      chosen.has(e)
        ? [{ ...common, url: e.url, title: e.title, uploader: e.uploader, thumbnail: e.thumbnail, duration: e.duration, playlistTitle: e.item ? undefined : list.title, playlistIndex: i + 1, item: e.item }]
        : [],
    );
  }
  if (info) {
    const cut = trim?.range();
    return [
      {
        ...common,
        url: info.url,
        title: info.title,
        uploader: info.uploader,
        thumbnail: picture.url ?? info.thumbnail,
        duration: info.duration,
        isLive: info.isLive,
        trimStart: cut?.start,
        trimEnd: cut?.end,
        infoFile: info.infoFile,
      },
    ];
  }
  return [{ ...common, url: link, title: early?.title ?? '', uploader: early?.uploader ?? null, thumbnail: early?.thumbnail ?? null, duration: null }];
}

async function download() {
  if (!info && (await api.isList(link))) return toast(t.waitList);
  const items = jobs();
  if (!items?.length) return toast(t.pickOne);

  // La foto viaja del panel a su tarjeta en la cola.
  const flying = picture.img;
  flying.style.viewTransitionName = 'loot';
  let landed: HTMLElement | null = null;
  const { changed, finished } = slide(async () => {
    const card = cardArrives();
    await api.add(items);
    landed = await card;
    flying.style.viewTransitionName = '';
    showQueue();
    clean();
    if (landed) landed.style.viewTransitionName = 'loot';
  });
  finished.then(() => landed && (landed.style.viewTransitionName = ''));
  await changed;
  mood('happy', 1600);
  url.focus();
}

form.onsubmit = (e) => {
  e.preventDefault();
  const text = url.value.trim();
  if (!isLink(text)) {
    toast(t.needHttp);
    url.focus();
  } else if (text !== link || state() === 'empty' || state() === 'error') {
    read(text);
  } else {
    download().catch(toast);
  }
};

// ---------------------------------------------------------------- entradas

/** Un enlace que llega de fuera: pegado, soltado o desde el historial. */
export function take(next: string) {
  if (next !== link) read(next);
}

export async function offerClipboard() {
  if (!settings.clipboardWatch || url.value) return;
  const found = await api.clipboardLink();
  if (found && found !== offered && !url.value) read(found);
}

/** Vuelve a escribir el panel, por si ha cambiado el idioma. */
export function rewriteLink() {
  if (state() === 'empty') {
    say(...t.askLink);
    hint();
    stage();
  } else if (info?.kind === 'video') {
    showVideo(info, turn);
  } else if (info || state() === 'error') {
    read(link, info?.kind === 'playlist');
  }
  renderChoices();
  renderGo();
}

export function mountLink() {
  say(...t.askLink);
  hint();
  mountScene(url);
  dye(BRAND);
  stage();
  form.querySelector<HTMLInputElement>(`input[name=format][value=${settings.format === 'mp3' ? 'mp3' : 'mp4'}]`)!.checked = true;
  $('clear').append(icon('close'));
  $('paste').append(icon('paste'));
  $('clear').onclick = () => {
    morph(clean);
    url.focus();
  };
  $('paste').onclick = async () => {
    const found = await api.clipboardLink().catch(() => null);
    if (found) take(found);
    else toast(t.nothingCopied);
  };
  url.oninput = () => {
    const text = url.value.trim();
    clearTimeout(debounce);
    if (!text) morph(clean);
    else if (isLink(text) && text !== link) debounce = window.setTimeout(() => read(text), 350);
  };
  for (const r of form.querySelectorAll<HTMLInputElement>('input[name=format]')) {
    r.onchange = () => {
      renderChoices();
      renderGo();
      save({ format: r.value }).catch(toast);
    };
  }

  const typing = (t: EventTarget | null) => t instanceof HTMLInputElement && /^(text|search)$/.test(t.type);
  addEventListener('paste', (e) => {
    const text = e.clipboardData?.getData('text').trim() ?? '';
    if (typing(e.target) || !isLink(text)) return;
    e.preventDefault();
    take(text);
  });
  addEventListener('keydown', (e) => {
    if (e.key === 'Escape' && state() !== 'empty') morph(clean);
  });

  // Arrastrar un enlace desde el navegador.
  let over = 0;
  addEventListener('dragover', (e) => {
    e.preventDefault();
    pane.classList.add('drop');
    clearTimeout(over);
    over = window.setTimeout(() => pane.classList.remove('drop'), 180);
  });
  addEventListener('drop', (e) => {
    e.preventDefault();
    pane.classList.remove('drop');
    const text = (e.dataTransfer?.getData('text/uri-list') || e.dataTransfer?.getData('text') || '').split('\n')[0].trim();
    if (isLink(text)) take(text);
    else toast(t.notALink);
  });
  addEventListener('focus', () => offerClipboard().catch(() => {}));
}
