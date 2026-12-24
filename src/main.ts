import { listen } from '@tauri-apps/api/event';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { api, type Engines, type HistoryEntry, type Job, type PhoneState } from './api';
import { mountHistory, renderHistory } from './history';
import { t } from './i18n';
import { mountLink, offerClipboard, rewriteLink, take } from './link';
import { mountPhone, openPhone, renderPhone } from './phone';
import { onShowQueue, renderQueue, rewriteQueue, updateJob } from './queue';
import { loadSettings, onRewrite, renderFolder, renderSettings } from './settings';
import { drawSack, mountSprites } from './sprites';
import { $, act, h, icon, size, toast } from './util';

const win = getCurrentWindow();
mountSprites();
$('min').append(icon('min'));
$('max').append(icon('max'));
$('close').append(icon('shut'));
$('phone-tab').prepend(icon('phone'));
$('min').onclick = () => win.minimize();
$('max').onclick = () => win.toggleMaximize();
$('close').onclick = () => win.close();

const tabs = [...document.querySelectorAll<HTMLButtonElement>('[data-view]')];
function show(view: string) {
  for (const b of tabs) {
    const on = b.dataset.view === view;
    $(`view-${b.dataset.view}`).hidden = !on;
    if (on) b.setAttribute('aria-current', 'page');
    else b.removeAttribute('aria-current');
  }
  $('foot').hidden = view !== 'queue';
  if (view === 'settings') renderSettings().catch(toast);
  if (view === 'phone') openPhone().catch(toast);
}
/** La letra de las pestañas es de píxel y no puede encoger a medias: o cabe, o se usa la pequeña. */
function fitTabs() {
  const nav = document.querySelector('nav')!;
  nav.classList.remove('tight');
  const last = nav.lastElementChild!.getBoundingClientRect();
  nav.classList.toggle('tight', innerWidth < 820 || last.right > innerWidth - 142);
}
for (const b of tabs) b.onclick = () => show(b.dataset.view!);

function renderEngines(e: Engines) {
  const el = $('engines');
  // Con todo instalado se puede trabajar, aunque no haya conexión para actualizar.
  el.hidden = e.ready && !e.step;
  if (e.step) {
    const bar = h('i');
    bar.style.transform = `scaleX(${e.total ? e.done / e.total : 0})`;
    el.replaceChildren(
      h('p', {}, t.fetching(e.step, size(e.done) || '0 MB', size(e.total)) + (e.ready ? '' : t.firstTime)),
      h('div', { className: 'bar' }, bar),
    );
  } else if (e.error) {
    el.replaceChildren(h('p', {}, e.error), act(t.retry, () => api.updateEngines()));
  } else {
    el.replaceChildren(h('p', {}, t.preparing));
  }
}

/** Lo que no está en la página, sino hecho aquí, hay que volver a hacerlo con el idioma nuevo. */
async function rewrite() {
  const [jobs, engines, phone] = await Promise.all([api.queue(), api.engines(), api.phone(), renderFolder()]);
  rewriteQueue(jobs);
  renderHistory();
  renderEngines(engines);
  renderPhone(phone);
  rewriteLink();
  fitTabs();
}

async function start() {
  // La pared lleva el titular pintado: la letra tiene que estar antes.
  await Promise.all([loadSettings(), document.fonts.load('24px "Ladronzuelo"')]);
  // También salta si la ventana pasa a una pantalla con otra escala.
  new ResizeObserver(fitTabs).observe(document.querySelector('nav')!);
  drawSack();
  mountHistory(take);
  mountLink();
  mountPhone();
  onShowQueue(() => show('queue'));
  onRewrite(rewrite);
  $('open-folder').onclick = () => api.openFolder().catch(toast);
  $('clear-done').onclick = () => api.clearDone().catch(toast);

  await Promise.all([
    listen<Job[]>('queue', (e) => renderQueue(e.payload)),
    listen<Job>('job', (e) => updateJob(e.payload)),
    listen<HistoryEntry[]>('history', (e) => renderHistory(e.payload)),
    listen<Engines>('engines', (e) => renderEngines(e.payload)),
    listen<PhoneState>('phone', (e) => renderPhone(e.payload)),
  ]);
  const [jobs, past, engines, phone] = await Promise.all([api.queue(), api.history(), api.engines(), api.phone(), renderFolder(), document.fonts.ready]);
  rewriteQueue(jobs);
  renderHistory(past);
  renderEngines(engines);
  renderPhone(phone);
  $('url').focus();
  await api.ready();
  if (engines.ready) offerClipboard().catch(() => {});
}
start().catch((e) => {
  toast(e);
  api.ready();
});
