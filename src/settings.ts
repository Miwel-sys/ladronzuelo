import { api, type Settings } from './api';
import { $, act, h, toast } from './util';

type Key = keyof Settings;

export let settings: Settings;

export async function loadSettings() {
  settings = await api.settings();
  applyTheme();
}

export async function save(patch: Partial<Settings>) {
  settings = await api.saveSettings({ ...settings, ...patch });
  applyTheme();
}

function applyTheme() {
  if (settings.theme === 'system') delete document.documentElement.dataset.theme;
  else document.documentElement.dataset.theme = settings.theme;
}

const words = (label: string, note?: string) => h('span', {}, label, note && h('small', {}, note));

const row = (label: string, control: HTMLElement, note?: string) => h('div', { className: 'set' }, words(label, note), control);

function toggle(key: Key, label: string, note?: string) {
  const input = h('input', { type: 'checkbox', className: 'switch', checked: settings[key] as boolean });
  input.setAttribute('role', 'switch');
  input.onchange = () => save({ [key]: input.checked }).catch(toast);
  return h('label', { className: 'set' }, words(label, note), input);
}

/** Pocas opciones, todas a la vista. */
function pick(key: Key, label: string, options: [string, string][], note?: string) {
  const current = String(settings[key]);
  const seg = h(
    'fieldset',
    { className: 'seg' },
    h('legend', { className: 'sr' }, label),
    ...options.map(([value, text]) => {
      const input = h('input', { type: 'radio', name: key, value, checked: value === current });
      input.onchange = () => save({ [key]: typeof settings[key] === 'number' ? Number(value) : value }).then(renderSettings).catch(toast);
      return h('label', {}, input, h('span', {}, text));
    }),
  );
  return row(label, seg, note);
}

const group = (title: string, ...rows: (HTMLElement | false)[]) => h('div', { className: 'group' }, h('h2', {}, title), ...rows);

export async function renderSettings() {
  const [folder, browsers, engines] = await Promise.all([api.outputFolder(), api.browsers(), api.engines()]);

  const speeds: [string, string][] = [['0', 'Libre'], ['2000', '2'], ['5000', '5'], ['10000', '10'], ['20000', '20']];
  const speed = String(settings.speedLimit);
  if (!speeds.some(([v]) => v === speed)) speeds.push([speed, String(settings.speedLimit / 1000)]);

  const langs = h('input', { type: 'text', value: settings.subtitleLangs });
  langs.setAttribute('aria-label', 'Idiomas de los subtítulos');
  langs.onchange = () => save({ subtitleLangs: langs.value.replace(/\s/g, '') || 'es,en' }).catch(toast);

  const browser = h('select', {}, h('option', { value: 'off' }, 'Ninguno'), ...browsers.map((b) => h('option', { value: b.id }, b.label)));
  browser.value = browsers.some((b) => b.id === settings.cookiesBrowser) ? settings.cookiesBrowser : 'off';
  browser.setAttribute('aria-label', 'Navegador');
  browser.onchange = () => save({ cookiesBrowser: browser.value }).then(renderSettings).catch(toast);

  const focused = document.activeElement instanceof HTMLInputElement ? document.activeElement : null;
  const again = focused?.name && `input[name="${focused.name}"][value="${focused.value}"]`;

  $('settings').replaceChildren(
    group(
      'Descargas',
      row(
        'Carpeta',
        act('Cambiar', async () => {
          const dir = await api.pickFolder();
          if (!dir) return;
          await save({ outputDir: dir });
          await Promise.all([renderSettings(), renderFolder()]);
        }),
        folder,
      ),
      pick('concurrency', 'A la vez', ['1', '2', '3', '4', '5', '6'].map((n) => [n, n])),
      pick('speedLimit', 'Velocidad máxima', speeds, 'En MB por segundo'),
      toggle('organizeByPlaylist', 'Una carpeta para cada lista'),
      toggle('skipDownloaded', 'En las listas, saltar lo que ya tengo'),
    ),
    group(
      'Subtítulos',
      pick('subtitles', 'Guardarlos', [['off', 'No'], ['embed', 'Dentro del vídeo'], ['file', 'En un SRT']]),
      settings.subtitles !== 'off' && row('Idiomas', langs, 'Por orden y con comas, como es,en'),
    ),
    group(
      'Sitios que piden cuenta',
      row('Usar mi sesión de', browser, 'Para Instagram y parecidos. Firefox es el que menos pegas pone'),
      settings.cookiesBrowser !== 'off' && pick('cookiesScope', 'Usarla en', [['auth', 'Instagram y Facebook'], ['all', 'Todos los sitios']]),
    ),
    group(
      'Aplicación',
      pick('theme', 'Aspecto', [['system', 'Como Windows'], ['light', 'Claro'], ['dark', 'Oscuro']]),
      toggle('clipboardWatch', 'Coger el enlace copiado al volver a la ventana'),
      toggle('hotkey', 'Atajo Ctrl+Mayús+D', 'Descarga el enlace copiado aunque la ventana esté minimizada'),
      toggle('notifications', 'Avisar al terminar'),
      toggle('autoUpdate', 'Mantener yt-dlp al día', 'YouTube cambia a menudo y las versiones viejas dejan de funcionar'),
      row(
        `yt-dlp ${engines.version ?? 'sin instalar'}`,
        act('Buscar versión nueva', async () => {
          await api.updateEngines();
          const now = await api.engines();
          if (now.error) throw now.error;
          toast(now.version === engines.version ? 'Ya tienes la última.' : `Actualizado a la ${now.version}.`);
          await renderSettings();
        }),
        'El programa que descarga',
      ),
    ),
  );
  if (again) $('settings').querySelector<HTMLInputElement>(again)?.focus({ preventScroll: true });
}

/** La carpeta de destino, siempre a la vista al pie. */
export async function renderFolder() {
  const path = await api.outputFolder();
  const b = $('open-folder');
  b.replaceChildren(h('span', {}, 'Se guarda en'), h('b', {}, path.split(/[\\/]/).filter(Boolean).pop() ?? path));
  b.title = path;
}
