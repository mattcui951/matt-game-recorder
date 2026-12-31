// npm test. What each stored appearance value turns into. The app's own modules are loaded through
// Vite, which reads their TypeScript, Svelte runes and imports as the app does.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { after, test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { createServer } from 'vite';

const root = fileURLToPath(new URL('..', import.meta.url));
const server = await createServer({ root, logLevel: 'error', appType: 'custom', server: { middlewareMode: true, hmr: false, watch: null } });
after(() => server.close());
const A = await server.ssrLoadModule('/src/lib/appearance.ts');
const { i18n } = await server.ssrLoadModule('/src/lib/i18n.svelte.ts');
const T = await server.ssrLoadModule('/src/lib/themes.ts');

const theme = A.themeById(A.DEFAULT_APPEARANCE, 'cafe');
const vars = (patch = {}) => A.cssVars({ ...A.DEFAULT_APPEARANCE, ...patch }, theme, theme.colors);
const sizes = (patch) => Object.fromEntries(['ts', 'sp', 'hk', 'wk', 'ik', 'thumb', 'lh'].map((k) => [k, vars(patch)['--' + k]]));

test('the default sizes', () => {
  assert.deepEqual(sizes(), { ts: '1', sp: '1', hk: '1.080', wk: '1.080', ik: '1.060', thumb: '128px', lh: '1.5' });
});

test('text size: rounded to a step, kept in range, 100 when broken', () => {
  for (const [stored, ts] of [[80, '0.8'], [100, '1'], [125, '1.25'], [150, '1.5'], [79, '0.8'], [151, '1.5'], [102, '1'], [103, '1.05'], ['120', '1'], [null, '1'], [undefined, '1'], [NaN, '1']]) {
    assert.equal(vars({ textSize: stored })['--ts'], ts, String(stored));
  }
  assert.deepEqual(sizes({ textSize: 150 }), { ts: '1.5', sp: '1', hk: '1.485', wk: '1.620', ik: '1.378', thumb: '128px', lh: '1.5' });
  assert.deepEqual(sizes({ textSize: 80 }), { ts: '0.8', sp: '1', hk: '0.918', wk: '0.864', ik: '0.933', thumb: '128px', lh: '1.5' });
});

test('spacing', () => {
  assert.deepEqual(sizes({ density: 'compact' }), { ts: '1', sp: '0.7', hk: '0.950', wk: '1.080', ik: '1.060', thumb: '88px', lh: '1.4' });
  assert.deepEqual(sizes({ density: 'spacious' }), { ts: '1', sp: '1.35', hk: '1.274', wk: '1.080', ik: '1.060', thumb: '168px', lh: '1.6' });
  for (const broken of ['roomy', 'toString', 7, undefined]) assert.deepEqual(sizes({ density: broken }), sizes(), String(broken));
});

test('match details, spacing and text colour words are checked here too', () => {
  for (const [stored, got] of [['simple', 'simple'], ['standard', 'standard'], ['full', 'full'], ['all', 'standard'], [undefined, 'standard']]) assert.equal(A.detailOf({ detail: stored }), got);
  for (const [stored, got] of [['compact', 'compact'], ['spacious', 'spacious'], ['wide', 'standard']]) assert.equal(A.densityOf({ density: stored }), got);
  for (const [stored, got] of [['', ''], ['soft', 'soft'], ['bright', 'bright'], ['warm', 'warm'], ['#A0b1C2', '#A0b1C2'], ['pink', ''], ['#12345', ''], [5, ''], [['#000000'], '']]) {
    assert.equal(A.textColorOf({ textColor: stored }), got, String(stored));
  }
});

test('corners', () => {
  for (const [stored, md] of [['sharp', '2px'], ['default', '6px'], ['round', '9px'], ['oval', '6px']]) assert.equal(vars({ corners: stored })['--r-md'], md, stored);
});

test('the four font roles', () => {
  const first = (v) => v.split(',')[0];
  const auto = vars();
  assert.equal(first(auto['--font-ui']), `"${A.DEFAULT_FONT_UI}"`.replace('"System UI"', 'system-ui'));
  // Automatic: titles and numbers in the interface font, the scoreboard face for big scores only.
  assert.equal(auto['--font-title'], auto['--font-ui']);
  assert.equal(auto['--font-num'], auto['--font-ui']);
  assert.equal(first(auto['--font-display']), '"Rajdhani"');
  const chosen = vars({ fontUi: 'Verdana', fontScore: 'Chakra Petch' });
  assert.equal(first(chosen['--font-ui']), '"Verdana"');
  for (const role of ['title', 'num', 'display']) assert.equal(first(chosen[`--font-${role}`]), '"Chakra Petch"', role);
});

test('the interface language leads the fallback fonts', () => {
  const lead = { 'zh-CN': 'Microsoft YaHei UI', 'zh-TW': 'Microsoft JhengHei UI', ja: 'Yu Gothic UI', ko: 'Malgun Gothic', en: 'Microsoft YaHei UI' };
  const all = ['Microsoft YaHei UI', 'PingFang SC', 'Microsoft JhengHei UI', 'PingFang TC', 'Yu Gothic UI', 'Hiragino Sans', 'Malgun Gothic', 'Apple SD Gothic Neo'];
  const before = i18n.locale;
  for (const [locale, font] of Object.entries(lead)) {
    i18n.locale = locale;
    const stack = vars({ fontUi: 'Verdana' })['--font-ui'];
    const cjk = stack.split(', ').map((f) => f.replace(/['"]/g, '')).filter((f) => all.includes(f));
    assert.equal(cjk[0], font, locale);
    assert.deepEqual([...cjk].sort(), [...all].sort(), locale);
    assert.ok(stack.endsWith('system-ui, sans-serif'), stack);
  }
  i18n.locale = before;
});

test('timeline marks: unchanged up to 100 %, then a slow growth', () => {
  assert.equal(A.markK(0.8), 1);
  assert.equal(A.markK(1), 1);
  assert.equal(A.markK(1.5), 1.2);
});

test('text roles: the sizes of the plan, and nothing under 11 px', () => {
  const css = readFileSync(new URL('../src/app.css', import.meta.url), 'utf8');
  const roles = [...css.matchAll(/^\s*--fs-(\w+):\s*([^;]+);/gm)].map(([, name, rule]) => [name, new Function('ts', `return ${rule.replaceAll('var(--ts)', 'ts').replaceAll('px', '').replaceAll('calc', '').replaceAll('max', 'Math.max')}`)]);
  const at = (ts) => Object.fromEntries(roles.map(([name, size]) => [name, size(ts)]));
  assert.deepEqual(at(1), { tag: 12, note: 13, label: 14, body: 15, title: 16, section: 18, page: 24, score: 27, hero: 33 });
  for (let percent = 80; percent <= 150; percent += 5) {
    for (const [name, size] of Object.entries(at(percent / 100))) assert.ok(size >= 11, `--fs-${name} is ${size}px at ${percent} %`);
  }
});

const look = (patch = {}) => ({ ...structuredClone(A.DEFAULT_APPEARANCE), ...patch });
const colorsOf = (id, textColor = '', overrides = {}) => A.themeColors(look({ theme: id, textColor, overrides }), id);

/** What section 3 of the plan asks of a theme's applied colors; returns what fails. */
function unreadable(c, picked) {
  const bad = [];
  const need = (key, surfaces, min) => {
    const got = Math.min(...surfaces.map((s) => T.contrast(c[key], c[s])));
    if (got < min) bad.push(`${key} ${got.toFixed(2)} < ${min}`);
  };
  const all = T.SURFACES;
  need('text', all, 4.5);
  need('text', ['bg', 'bgSunk', 'panel'], 7);
  need('text2', all, 4.5);
  need('text3', all, 4.5);
  need('you', all, 4.5);
  need('objective', all, 4.5);
  for (const key of ['death', 'win', 'assist', 'warn', 'mark']) need(key, all.slice(0, 4), 4.5);
  if (T.contrast(c.youInk, c.you) < 4.5) bad.push('youInk on you');
  if (picked) for (const key of T.ACCENTS) if (T.distance(c.text, c[key]) < 0.1) bad.push(`text too close to ${key}: ${T.distance(c.text, c[key]).toFixed(3)}`);
  return bad;
}

test('every theme with every text color stays readable and its accents stay apart', () => {
  const bad = [];
  let cases = 0;
  for (const th of T.THEMES) {
    const own = th.colors;
    for (const textColor of ['', 'soft', 'bright', 'warm', '#000000', '#ffffff', '#808080', own.bg, own.panel3, '#ff0000', '#00ff00', '#0000ff', '#ffff00', own.death, own.you, own.win]) {
      const c = colorsOf(th.id, textColor);
      cases++;
      for (const fault of unreadable(c, !!textColor)) bad.push(`${th.id} ${textColor || 'from theme'}: ${fault}`);
      for (const [i, a] of T.ACCENTS.entries()) for (const b of T.ACCENTS.slice(i + 1)) if (T.distance(c[a], c[b]) < 0.055) bad.push(`${th.id} ${textColor || 'from theme'}: ${a} and ${b} look alike`);
    }
  }
  assert.equal(cases, 448);
  assert.deepEqual(bad, []);
});

test('text color: the choices give their colors, a picked one is calmed, nothing stored changes', () => {
  // On a theme dark enough, and one light enough, that no correction is needed.
  for (const [choice, dark, light] of [['soft', '#cdd3da', '#343c45'], ['bright', '#ffffff', '#000000'], ['warm', '#f2e4cc', '#3b2d1c']]) {
    assert.equal(colorsOf('cafe', choice).text, dark, choice);
    assert.equal(colorsOf('cafe-day', choice).text, light, choice);
  }
  assert.equal(colorsOf('cafe', '').text, T.THEMES[0].colors.text);
  assert.equal(colorsOf('cafe', 'bright').text2, T.blend('#ffffff', T.THEMES[0].colors.bg, 0.1));
  const [, a, b] = T.oklab(T.calm('#ff0000'));
  assert.ok(Math.hypot(a, b) <= 0.065, `chroma ${Math.hypot(a, b)}`);
  assert.equal(T.calm('#808080'), '#808080');
  const stored = look({ textColor: '#000000', overrides: { cafe: { death: '#200000' } } });
  const was = structuredClone(stored);
  const applied = A.themeColors(stored, 'cafe');
  assert.notEqual(applied.death, '#200000');
  assert.equal(A.storedColors(stored, 'cafe').death, '#200000');
  assert.deepEqual(stored, was);
});

test('the color of manual marks is held to the rule of the accents', () => {
  const colors = colorsOf('cafe', '', { cafe: { mark: '#202020' } });
  assert.notEqual(colors.mark, '#202020');
  assert.deepEqual(unreadable(colors, false), []);
});

test('a custom theme whose surfaces are too far apart is pulled together until text can be read', () => {
  const colors = colorsOf('cafe', '', { cafe: { panel: '#ffffff', panel3: '#cccccc' } });
  assert.deepEqual(unreadable(colors, false), []);
  assert.notEqual(colors.panel, '#ffffff');
  assert.equal(colors.bg, T.THEMES[0].colors.bg);
  // A middle gray background cannot give 7:1; text is still the best of black and white.
  const grey = colorsOf('cafe', '', { cafe: { bg: '#777777' } });
  assert.ok(['#000000', '#ffffff'].includes(grey.text), grey.text);
});
