// Runs the UI in Playwright's headless shell with made-up data: a Vite dev server for the app, and
// every backend request answered here. Never starts the app itself.
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright';
import { createServer } from 'vite';
import { championIcon, fillEveryKind, FONTS, IDLE, library, live, projects, scene, settings } from './fixtures/preview-data.mjs';

const FAKE = 'http://fixtures.test/';
const STATE = '/src/lib/state.svelte.ts';

export async function startPreview() {
  const root = fileURLToPath(new URL('..', import.meta.url));
  const server = await createServer({ root, logLevel: 'error', server: { port: 1437, strictPort: false, hmr: false } });
  await server.listen();
  // No channel, no headless option: the headless shell.
  const browser = await chromium.launch();
  const url = server.resolvedUrls.local[0];
  return {
    url,
    browser,
    open: (options) => openApp(browser, url, options),
    close: async () => {
      await browser.close();
      await server.close();
    },
  };
}

/**
 * A new window of the app. `appearance`, `ui`, `general` and `lol` are laid over the made-up
 * settings; `full` gives the first match every kind of event; `dashboard` opens the live window;
 * `room` leaves space for only that many more matches; `query` adds other preview parameters.
 */
async function openApp(browser, url, { w = 1440, h = 900, dsf = 1, lang = 'zh-CN', appearance = {}, ui = {}, general = {}, lol = {}, full = false, dashboard = false, platform = 'windows', room, query = '' } = {}) {
  const context = await browser.newContext({ viewport: { width: w, height: h }, deviceScaleFactor: dsf, reducedMotion: 'reduce' });
  await context.route(FAKE + '**', (route) => {
    const path = decodeURIComponent(new URL(route.request().url()).pathname.slice(1));
    const headers = { 'access-control-allow-origin': '*' };
    const json = (body) => route.fulfill({ json: body, headers });
    const svg = (body) => route.fulfill({ body, contentType: 'image/svg+xml', headers });
    if (path === 'dev/settings') {
      const s = settings();
      Object.assign(s.appearance, appearance);
      Object.assign(s.ui, ui);
      Object.assign(s.general, { language: lang }, general);
      Object.assign(s.games.lol, lol);
      return json(s);
    }
    if (path === 'dev/library') return json(full ? fillEveryKind(library()) : library());
    if (path === 'dev/status') return json(dashboard ? live() : IDLE);
    if (path === 'dev/projects') return json(projects());
    if (path === 'dev/jobs') return json([]);
    if (path === 'dev/fonts') return json(FONTS);
    if (path.startsWith('art/')) {
      const name = path.slice(4);
      return svg(name.includes('_splash') ? scene(name) : championIcon(name.replace('.png', '')));
    }
    if (path.endsWith('.svg')) return svg(scene(path));
    return route.fulfill({ status: 404, headers });
  });
  const page = await context.newPage();
  page.errors = [];
  page.on('pageerror', (e) => page.errors.push(e.message));
  await page.clock.setFixedTime(new Date(2026, 11, 30, 23, 0));
  await page.goto(`${url}?media=${FAKE}&platform=${platform}${room === undefined ? '' : `&room=${room}`}${query}${dashboard ? '#dashboard' : ''}`);
  await page.waitForSelector('.shell, .dash', { timeout: 30_000 });
  await settle(page);
  return page;
}

/** Fonts and pictures are in, and the last change has been drawn. */
export async function settle(page, ms = 150) {
  await page.evaluate(async () => {
    await document.fonts.ready;
    await Promise.all([...document.images].filter((i) => i.loading !== 'lazy').map((i) => i.decode().catch(() => {})));
  });
  await page.waitForTimeout(ms);
  await page.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))));
}

/** Go to a route, remounting the view even when it is the current one. */
export async function go(page, route) {
  await page.evaluate(async ([state, route]) => {
    const S = await import(state);
    S.go({ name: 'library', tab: route.name === 'library' && route.tab === 'favorites' ? 'deleted' : 'favorites' });
    await new Promise(requestAnimationFrame);
    if (route.name !== 'library') S.go({ name: 'editor' });
    await new Promise(requestAnimationFrame);
    S.go(route);
  }, [STATE, route]);
  await settle(page);
}

export async function setAppearance(page, patch, ui = {}) {
  await page.evaluate(async ([state, patch, ui]) => {
    const S = await import(state);
    S.setAppearance((a) => Object.assign(a, patch));
    Object.assign(S.ui, ui);
  }, [STATE, patch, ui]);
}

export const SETTINGS_PAGES = ['general', 'appearance', 'capture', 'screen', 'storage', 'licenses', 'lol', 'tft'];

/** The six panels: how to get there and what opens them. */
export const PANELS = {
  disk: { route: { name: 'library', tab: 'sessions' }, button: 'header.bar .tools .pill >> nth=0' },
  events: { route: { name: 'library', tab: 'sessions' }, button: 'header.bar .tools .pill >> nth=1' },
  layout: { route: { name: 'library', tab: 'sessions' }, button: 'header.bar .tools .pop-root .icon-btn >> nth=-1' },
  supercut: { route: { name: 'library', tab: 'sessions' }, button: '.find .pop-root button >> nth=0' },
  import: { route: { name: 'library', tab: 'sessions' }, button: '.find .pop-root button >> nth=1' },
  filters: { route: { name: 'library', tab: 'sessions' }, button: '.find .pop-root .icon-btn' },
};

/** Every screen of the main window, as `{ name: { route, ui?, open? } }`. */
export const SCREENS = {
  'library-list': { route: { name: 'library', tab: 'sessions' }, ui: { libraryView: 'table' } },
  'library-grid': { route: { name: 'library', tab: 'sessions' }, ui: { libraryView: 'grid' } },
  favourites: { route: { name: 'library', tab: 'favorites' } },
  'recently-deleted': { route: { name: 'library', tab: 'deleted' } },
  match: { route: { name: 'session', sessionId: 's0' } },
  projects: { route: { name: 'editor' } },
  editor: { route: { name: 'editor', projectId: 'p1' } },
  ...Object.fromEntries(SETTINGS_PAGES.map((p) => ['settings-' + p, { route: { name: 'settings', page: p } }])),
  ...Object.fromEntries(Object.entries(PANELS).map(([p, x]) => ['panel-' + p, { route: x.route, ui: { libraryView: 'table' }, open: x.button }])),
};

/** Show one of `SCREENS`. Fails if the wrong screen is open. */
export async function show(page, name) {
  const s = SCREENS[name];
  // A click elsewhere closes the panel of the screen before.
  await page.mouse.click(1, page.viewportSize().height - 1);
  await setAppearance(page, {}, { libraryView: 'table', ...s.ui });
  await go(page, s.route);
  if (s.open) {
    await page.locator(s.open).click({ timeout: 5000 });
    await settle(page);
  }
  const at = await page.evaluate(() => ({
    settings: !!document.querySelector('.snav'),
    match: !!document.querySelector('.player, .toolbar .tools'),
    editor: !!document.querySelector('.p-open, .frame-wrap'),
    library: !!document.querySelector('.tabs'),
    panel: !!document.querySelector('.pop'),
  }));
  const want = s.route.name === 'session' ? 'match' : s.route.name;
  if (!at[want] || at.panel !== !!s.open) throw new Error(`wrong screen for ${name}: ${JSON.stringify(at)}`);
}
