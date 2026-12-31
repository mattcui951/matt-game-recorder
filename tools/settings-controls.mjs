// Every control of the Settings pages with what it writes, read from the preview: each one is
// operated and the stored keys that change (or the commands sent) are noted. The list from before the
// pages were regrouped is fixtures/settings-controls.json; layout.test.mjs holds the pages to it.
import { go, settle } from './preview.mjs';

const MODES = ['manual', 'highlights', 'session', 'match'];

/** Every control of one rendered page, tagged with data-ctl so it can be operated. Runs in the page. */
const list = () => {
  const root = document.querySelector('.settings-page');
  root.querySelectorAll('details').forEach((d) => (d.open = true));
  const clean = (s) => (s ?? '').replace(/\s+/g, ' ').trim();
  const groups = [...root.querySelectorAll('[role=radiogroup]')];
  const singles = [...root.querySelectorAll('button, input, select, textarea')].filter((e) => !e.closest('[role=radiogroup], [aria-hidden=true], .preview, .sample') && e.tabIndex !== -1);
  return [...groups, ...singles]
    .filter((e) => e.checkVisibility())
    .map((e, i) => {
      e.dataset.ctl = i;
      const labelled = e.getAttribute('aria-labelledby');
      const name = e.getAttribute('aria-label') || (labelled && document.getElementById(labelled).textContent) || e.labels?.[0]?.textContent || e.querySelector('strong, .tc-name > span')?.textContent || e.textContent;
      return clean(name);
    });
};

/** Change control `i` the way a user would, after `before` has put it where a change shows. */
function operate(i) {
  const e = document.querySelector(`[data-ctl="${i}"]`);
  const fire = (type) => e.dispatchEvent(new Event(type, { bubbles: true }));
  if (e.getAttribute('role') === 'radiogroup') e.querySelector('[role=radio][aria-checked=false], input[type=radio]:not(:checked)').click();
  else if (e.matches('select')) {
    e.value = [...e.options].find((o) => o.value !== e.value && !o.disabled).value;
    fire('change');
  } else if (e.matches('input[type=range]')) {
    e.value = Number(e.value) + Number(e.step || 1) * (Number(e.value) < Number(e.max || 100) ? 1 : -1);
    fire('input');
    fire('change');
  } else if (e.matches('input')) {
    e.value = e.type === 'number' ? '700' : e.type === 'color' || e.value.startsWith('#') ? '#123456' : 'typed';
    fire('input');
    fire('change');
  } else if (e.matches('.hk')) {
    e.click();
    // The ultimate key takes a letter; the others take any key.
    const key = e.textContent.includes('clear') || e.textContent.includes('清除') ? 'F9' : 'Q';
    e.dispatchEvent(new KeyboardEvent('keydown', { key, code: key === 'Q' ? 'KeyQ' : key, bubbles: true }));
  } else e.click();
}

/** `baseline` on the page, and every backend command noted in `window.calls`. Runs in the page. */
async function prepare(mode) {
  const S = await import('/src/lib/state.svelte.ts');
  const s = JSON.parse(JSON.stringify(S.app.settings));
  Object.assign(s.general, { discordPresence: true, language: 'en' });
  Object.assign(s.video, { force169: true });
  Object.assign(s.webcam, { enabled: true });
  Object.assign(s.storage, { ageLimitEnabled: true, mode: 'auto' });
  Object.assign(s.appearance, { followSystem: true, textSize: 105 });
  s.games.lol.captureMode = mode;
  window.baseline = JSON.stringify(s);
  const t = window.__TAURI_INTERNALS__;
  const invoke = t.invoke;
  window.calls = [];
  t.invoke = async (cmd, args, options) => {
    // disk_info is the app's own timer, not an answer to a control.
    if (!['save_settings', 'disk_info'].includes(cmd) && !cmd.startsWith('plugin:event')) window.calls.push(cmd);
    if (cmd === 'plugin:dialog|open' || cmd === 'plugin:dialog|save') return 'D:\\Elsewhere';
    if (cmd === 'list_devices') return { ...(await invoke(cmd, args, options)), webcams: ['Camera'] };
    return invoke(cmd, args, options);
  };
}

/** Back to the baseline, with `variant` laid over it. */
async function restore(page, variant) {
  await page.evaluate(async (variant) => {
    const S = await import('/src/lib/state.svelte.ts');
    const s = JSON.parse(window.baseline);
    if (variant === 'own-theme') {
      s.appearance.followSystem = false;
      s.appearance.customThemes = [{ id: 'custom-1', name: 'Mine', dark: true, colors: { bg: '#101010' } }];
      s.appearance.theme = 'custom-1';
    }
    if (variant === 'tweaked') Object.assign(s.appearance, { followSystem: false, theme: 'cafe', overrides: { cafe: { death: '#aa2233' } } });
    S.app.settings = s;
    S.setLanguage('en');
    S.setAppearance(() => {});
    S.app.update = { phase: variant === 'update' ? 'available' : 'idle', version: variant === 'update' ? '9.9.9' : null, progress: null, error: null, checkedAt: null };
    window.calls = [];
  }, variant);
}

/** The stored keys that differ from `from`, as dotted paths. */
const written = (page, from) =>
  page.evaluate(async (from) => {
    const S = await import('/src/lib/state.svelte.ts');
    const flat = (o, at, out) => {
      if (o && typeof o === 'object') for (const [k, v] of Object.entries(o)) flat(v, at ? `${at}.${k}` : k, out);
      else out[at] = o;
      return out;
    };
    const a = flat(JSON.parse(from), '', {});
    const b = flat(JSON.parse(JSON.stringify(S.app.settings)), '', {});
    return [...new Set([...Object.keys(a), ...Object.keys(b)])].filter((k) => a[k] !== b[k] && k !== 'appearance.windowBg').map((k) => k.replace(/custom-[a-z0-9]+/, 'custom'));
  }, from);

const current = (page) => page.evaluate(async () => JSON.stringify((await import('/src/lib/state.svelte.ts')).app.settings));
const frames = (page) => page.evaluate(() => new Promise((done) => setTimeout(() => requestAnimationFrame(() => requestAnimationFrame(done)), 0)));

/** The controls of one page in one state, as "name -> what it does". */
async function read(page, id, variant) {
  const open = async () => {
    await restore(page, variant);
    await go(page, { name: 'settings', page: id });
    // The question about moving the library only shows after a folder was chosen.
    if (variant === 'move') await page.locator('.settings-page .path-row button, .settings-page [data-move]').last().click();
    await frames(page);
    return page.evaluate(list);
  };
  const names = await open();
  const out = [];
  for (let i = 0; i < names.length; i++) {
    let before = await current(page);
    // A card or swatch that is already chosen writes nothing: choose a neighbour first.
    const chosen = await page.evaluate((i) => {
      const e = document.querySelector(`[data-ctl="${i}"]`);
      if (!e.matches('.on:not(.evtoggle):not(.toggle), .chosen, [aria-checked=true]:not([role=switch])')) return false;
      // A theme card's neighbour is in its own group; a group of one borrows from another.
      [...e.parentElement.children, ...document.querySelectorAll(`.settings-page .${e.classList[0]}`)].find((x) => x !== e).click();
      return true;
    }, i);
    if (chosen) {
      await frames(page);
      before = await current(page);
    }
    await page.evaluate(() => (window.calls = []));
    await page.evaluate(operate, i);
    await frames(page);
    const writes = await written(page, before);
    const calls = await page.evaluate(() => [...new Set(window.calls)]);
    out.push(`${names[i]} -> ${[writes.join(' '), calls.join(' ')].filter(Boolean).join(' ; ') || 'on screen only'}`);
    await restore(page, variant);
    await frames(page);
    // Put the settings back and tag the controls again; open the page anew if it still differs.
    if (calls.length || (await page.evaluate(list)).join() !== names.join()) await open();
  }
  return out;
}

/**
 * The controls of the pages `ids`, per platform and capture mode: each with the number of times it is
 * on screen across the pages.
 */
export async function settingsControls(preview, ids) {
  const variants = { updates: ['update'], general: ['update'], storage: ['move'], appearance: ['own-theme', 'tweaked'] };
  const found = {};
  for (const platform of ['windows', 'macos']) {
    const page = await preview.open({ lang: 'en', platform });
    await page.evaluate(prepare, 'match');
    const all = async (id, mode) => {
      await page.evaluate(async (mode) => {
        const s = JSON.parse(window.baseline);
        s.games.lol.captureMode = mode;
        window.baseline = JSON.stringify(s);
      }, mode);
      const most = new Map();
      for (const variant of ['', ...(variants[id] ?? [])]) {
        const here = new Map();
        for (const c of await read(page, id, variant)) here.set(c, (here.get(c) ?? 0) + 1);
        for (const [c, n] of here) most.set(c, Math.max(n, most.get(c) ?? 0));
      }
      return most;
    };
    const shown = ids.filter((id) => id !== 'tft' || platform === 'windows');
    const fixed = [];
    for (const id of shown) if (id !== 'lol') fixed.push(await all(id, 'match'));
    for (const mode of MODES) {
      const total = new Map();
      for (const part of [...fixed, await all('lol', mode)]) for (const [c, n] of part) total.set(c, (total.get(c) ?? 0) + n);
      found[`${platform} ${mode}`] = Object.fromEntries([...total].sort(([a], [b]) => a.localeCompare(b)));
    }
    if (page.errors.length) throw new Error(page.errors.join('; '));
    await page.context().close();
  }
  return found;
}
