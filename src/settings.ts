import { api, type Settings } from './api';
import { speak, t } from './i18n';
import { $, act, h, toast } from './util';

type Key = keyof Settings;

export let settings: Settings;
/** En Wayland no hay atajo que valga con la ventana por detrás: ni se ofrece ni se anuncia. */
export let hotkeyWorks = true;

export async function loadSettings() {
  const [saved, lang, works] = await Promise.all([api.settings(), api.language(), api.hotkeyWorks()]);
  settings = saved;
  hotkeyWorks = works;
  applyTheme();
  speak(lang);
}

/** Lo que hay que volver a escribir al cambiar de idioma. Lo pone main.ts. */
let rewrite: () => unknown = () => {};
export const onRewrite = (run: () => unknown) => (rewrite = run);

export async function save(patch: Partial<Settings>) {
  settings = await api.saveSettings({ ...settings, ...patch });
  applyTheme();
  if (!patch.language) return;
  speak(await api.language());
  await rewrite();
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

  const speeds: [string, string][] = [['0', t.noLimit], ['2000', '2'], ['5000', '5'], ['10000', '10'], ['20000', '20']];
  const speed = String(settings.speedLimit);
  if (!speeds.some(([v]) => v === speed)) speeds.push([speed, String(settings.speedLimit / 1000)]);

  const langs = h('input', { type: 'text', value: settings.subtitleLangs });
  langs.setAttribute('aria-label', t.subtitleLanguages);
  langs.onchange = () => save({ subtitleLangs: langs.value.replace(/\s/g, '') || t.usualSubtitles }).catch(toast);

  const browser = h('select', {}, h('option', { value: 'off' }, t.noBrowser), ...browsers.map((b) => h('option', { value: b.id }, b.label)));
  browser.value = browsers.some((b) => b.id === settings.cookiesBrowser) ? settings.cookiesBrowser : 'off';
  browser.setAttribute('aria-label', t.browser);
  browser.onchange = () => save({ cookiesBrowser: browser.value }).then(renderSettings).catch(toast);

  const focused = document.activeElement instanceof HTMLInputElement ? document.activeElement : null;
  const again = focused?.name && `input[name="${focused.name}"][value="${focused.value}"]`;

  $('settings').replaceChildren(
    group(
      t.downloads,
      row(
        t.folder,
        act(t.change, async () => {
          const dir = await api.pickFolder();
          if (!dir) return;
          await save({ outputDir: dir });
          await Promise.all([renderSettings(), renderFolder()]);
        }),
        folder,
      ),
      pick('concurrency', t.atOnce, ['1', '2', '3', '4', '5', '6'].map((n) => [n, n])),
      pick('speedLimit', t.maxSpeed, speeds, t.maxSpeedNote),
      toggle('organizeByPlaylist', t.folderPerList),
      toggle('skipDownloaded', t.skipOwned),
    ),
    group(
      t.subtitles,
      pick('subtitles', t.keepThem, [['off', t.no], ['embed', t.insideVideo], ['file', t.asSrt]]),
      settings.subtitles !== 'off' && row(t.languages, langs, t.languagesNote),
    ),
    group(
      t.accountSites,
      row(t.useSession, browser, t.useSessionNote),
      settings.cookiesBrowser !== 'off' && pick('cookiesScope', t.useOn, [['auth', t.onlyMeta], ['all', t.allSites]]),
    ),
    group(
      t.app,
      // Cada idioma, en el suyo: quien no entienda este tiene que poder salir de él.
      pick('language', t.language, [['system', t.likeSystem], ['es', 'Español'], ['en', 'English']]),
      pick('theme', t.look, [['system', t.likeSystem], ['light', t.light], ['dark', t.dark]]),
      toggle('clipboardWatch', t.watchClipboard),
      hotkeyWorks && toggle('hotkey', t.hotkey, t.hotkeyNote),
      toggle('notifications', t.notify),
      toggle('autoUpdate', t.autoUpdate, t.autoUpdateNote),
      row(
        `yt-dlp ${engines.version ?? t.notInstalled}`,
        act(t.checkUpdates, async () => {
          await api.updateEngines();
          const now = await api.engines();
          if (now.error) throw now.error;
          toast(now.version === engines.version ? t.upToDate : t.updated(now.version ?? ''));
          await renderSettings();
        }),
        t.ytdlpNote,
      ),
    ),
  );
  if (again) $('settings').querySelector<HTMLInputElement>(again)?.focus({ preventScroll: true });
}

/** La carpeta de destino, siempre a la vista al pie. */
export async function renderFolder() {
  const path = await api.outputFolder();
  const b = $('open-folder');
  b.replaceChildren(h('span', {}, t.savedIn), h('b', {}, path.split(/[\\/]/).filter(Boolean).pop() ?? path));
  b.title = path;
}
