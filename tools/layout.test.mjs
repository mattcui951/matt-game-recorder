// Layout checks in Playwright's headless shell with made-up matches. `npm run test:layout`.
// LAYOUT_SIZES=550x340,1100x680 narrows a run to those windows while working on a fault.
import test, { after, before } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import { hidden, probe } from './layout-probe.mjs';
import { go, SCREENS, setAppearance, SETTINGS_PAGES, settle, show, startPreview } from './preview.mjs';
import { settingsControls } from './settings-controls.mjs';

let preview;
before(async () => (preview = await startPreview()));
after(() => preview?.close());

// The made-up data has no champion list; the recorded groups use these names.
const ZH = { ahri: '阿狸', jinx: '金克丝', garen: '盖伦', leesin: '李青', lux: '拉克丝', thresh: '锤石', yasuo: '亚索', missfortune: '厄运小姐', kogmaw: '克格莫', orianna: '奥莉安娜' };

// Which moments 1.2.7 put together, per match and timeline width. The record keeps 1.2.7's words;
// Chinese has renamed the assist since.
const GROUPS = JSON.parse(fs.readFileSync(new URL('./fixtures/timeline-groups-1.2.7.json', import.meta.url), 'utf8').replaceAll('助攻击杀', '参与击杀'));
const WIDTHS = [600, 725, 900, 1105, 1700, 2300];

test('the timeline groups moments as 1.2.7 did, at default, small text and every spacing', { timeout: 300_000 }, async () => {
  const different = [];
  let cases = 0;
  for (const [key, lang, full] of [['zh-CN', 'zh-CN', false], ['en', 'en', false], ['ru', 'ru', false], ['zh-CN all kinds', 'zh-CN', true]]) {
    const page = await preview.open({ w: 2752, h: 1152, dsf: 1.25, lang, full, general: { layout: 'plain' } });
    if (lang !== 'en')
      await page.evaluate(async ([names, lang]) => {
        const f = await import('/src/lib/format.svelte.ts');
        f.championsLocal.names = names;
        f.championsLocal.locale = lang;
      }, [ZH, lang]);
    for (const [variant, patch] of [['default', {}], ['text 80', { textSize: 80 }], ['compact', { textSize: 100, density: 'compact' }], ['spacious', { density: 'spacious' }]]) {
      await setAppearance(page, patch);
      for (const id of full ? ['s0'] : ['s0', 's2', 's4', 's5', 's9']) {
        await go(page, { name: 'session', sessionId: id });
        for (const width of WIDTHS) {
          await page.evaluate((width) => Object.assign(document.querySelector('.tl').style, { width: width + 'px', flex: 'none' }), width);
          await page.waitForTimeout(60);
          const got = await page.evaluate(() => [...document.querySelectorAll('.tl .mark')].map((m) => [+(m.querySelector('.count')?.textContent || 1), m.getAttribute('aria-label')]));
          cases++;
          if (JSON.stringify(got) !== JSON.stringify(GROUPS[key][`${id} ${width}`])) different.push(`${variant}, ${key}, ${id} at ${width}px: ${JSON.stringify(got).slice(0, 300)}`);
        }
      }
    }
    assert.deepEqual(page.errors, []);
    await page.context().close();
  }
  assert.equal(cases, 384);
  assert.deepEqual(different, []);
});

// 10:05 puts the 10:00 label against the right edge. An hour, over many widths, also makes the
// moved label reach the one before it, which then has to go.
test("the ruler's time labels are complete and never overlap", async () => {
  const page = await preview.open();
  // Reduced motion leaves a 1 ms transition on everything, so a change can be read a frame late.
  await page.addStyleTag({ content: '*, *::before, *::after { transition: none !important }' });
  let covered = 0;
  for (const [duration, widths, end] of [[605, [null], '10:00'], [3605, Array.from({ length: 141 }, (_, i) => 400 + 5 * i), null]]) {
    await page.evaluate(async (duration) => {
      const S = await import('/src/lib/state.svelte.ts');
      for (const r of S.app.library.recordings) if (r.sessionId === 's0') r.duration = duration;
    }, duration);
    await go(page, { name: 'session', sessionId: 's0' });
    for (const textSize of [100, 125, 150]) {
      await setAppearance(page, { textSize });
      for (const width of widths) {
        if (width) await page.evaluate((width) => Object.assign(document.querySelector('.tl').style, { width: width + 'px', flex: 'none' }), width);
        // The timeline follows its new width, then the labels' own sizes are read back.
        await page.waitForFunction(() => document.querySelector('.tl .inner').style.width === document.querySelector('.tl .scroller').clientWidth + 'px');
        await settle(page, 20);
        const got = await page.evaluate(() => {
          const all = [...document.querySelectorAll('.tl .lbl')];
          const shown = all.filter((e) => getComputedStyle(e).visibility !== 'hidden').map((e) => ({ text: e.textContent, ...e.getBoundingClientRect().toJSON() }));
          const scroller = document.querySelector('.tl .scroller');
          return { shown, covered: all.length - shown.length, edge: document.querySelector('.tl .ruler').getBoundingClientRect().right, scrolls: scroller.scrollWidth - scroller.clientWidth };
        });
        const where = `${duration} s at ${textSize}%${width ? `, ${width}px` : ''}`;
        const last = got.shown.at(-1);
        if (end) assert.equal(last.text, end, where);
        assert.ok(last.right <= got.edge + 0.5, `${where}: ${last.text} passes the edge by ${last.right - got.edge}px`);
        got.shown.slice(1).forEach((l, i) => assert.ok(got.shown[i].right <= l.left + 0.5, `${where}: ${got.shown[i].text} overlaps ${l.text}`));
        assert.equal(got.scrolls, 0, `${where}: the timeline scrolls sideways`);
        covered += got.covered;
      }
    }
  }
  assert.ok(covered > 0, 'no width hid a label');
  assert.deepEqual(page.errors, []);
  await page.context().close();
});

const LANGS = ['zh-CN', 'zh-TW', 'en', 'ja', 'ko', 'es', 'fr', 'ru'];
const size = (s) => s.split('x').map(Number);
const only = process.env.LAYOUT_SIZES?.split(',');
const sizes = (list) => list.filter((s) => !only || only.includes(s));

/** Run `jobs` six at a time. */
async function pool(jobs) {
  await Promise.all(Array.from({ length: 6 }, async () => {
    for (let job; (job = jobs.shift()); ) await job();
  }));
}

/** Problems by "screen: fault", each with the places it showed up. */
function faults() {
  const found = new Map();
  return {
    add: (what, where) => (found.get(what) ?? found.set(what, []).get(what)).push(where),
    report: () => [...found].map(([what, where]) => `${what}  [${where.length}: ${where.slice(0, 5).join(', ')}]`),
  };
}

const ALL_SCREENS = [...Object.keys(SCREENS), 'match-supercut'];

/** The screens of the main window in one window size and language, for each look: [text size,
 *  spacing] or a patch of the appearance settings. */
const screens = (found, window, lang, looks, names = ALL_SCREENS) => async () => {
  const [w, h] = size(window);
  const page = await preview.open({ w, h, lang });
  for (const look of looks) {
    const patch = Array.isArray(look) ? { textSize: look[0], density: look[1] } : look;
    await setAppearance(page, patch);
    const where = `${window} ${lang} ${Object.values(patch).map((v) => JSON.stringify(v)).join(' ')}`;
    for (const name of names) {
      try {
        if (name === 'match-supercut') {
          await show(page, 'match');
          await page.locator('.toolbar .pop-root .icon-btn').first().click({ timeout: 5000 });
          await settle(page);
          assert.equal(await page.locator('.pop').count(), 1, 'the supercut panel did not open');
        } else {
          await show(page, name);
        }
        if (name.startsWith('settings-')) {
          await page.evaluate(() => document.querySelectorAll('details').forEach((d) => (d.open = true)));
          await settle(page, 50);
        }
        for (const fault of await page.evaluate(probe)) found.add(`${name}: ${fault}`, where);
      } catch (e) {
        found.add(`${name}: ${e.message.split('\n')[0]}`, where);
      }
    }
  }
  for (const error of page.errors) found.add(`page error: ${error}`, `${window} ${lang}`);
  await page.context().close();
};

test('every screen fits its window at every size, text size, spacing and language', { timeout: 3_600_000 }, async () => {
  const found = faults();
  const large = [[150, 'compact'], [150, 'spacious']];
  const other = [[80, 'compact'], [80, 'spacious'], [100, 'standard'], [100, 'compact'], [100, 'spacious'], [150, 'standard']];
  const jobs = [];
  // The screen sizes of common monitors at 100 to 200% scaling.
  for (const window of sizes(['683x384', '911x512', '960x540', '1100x680', '1280x720', '1366x768', '1707x960', '1920x1080', '2560x1440', '2752x1152', '3440x1440', '3840x2160'])) {
    for (const lang of LANGS) jobs.push(screens(found, window, lang, lang === 'zh-CN' ? [...large, ...other] : large));
  }
  // The smallest window at 200, 150 and 130% zoom, and zoomed wide and ultrawide screens.
  for (const window of sizes(['550x340', '733x453', '846x523', '1376x576', '2293x960', '1720x720'])) {
    for (const lang of LANGS) jobs.push(screens(found, window, lang, large));
  }
  await pool(jobs);
  assert.deepEqual(found.report(), []);
});

test('the old look, Less, More and a chosen text color fit too', { timeout: 1_800_000 }, async () => {
  const found = faults();
  const jobs = [];
  const base = { fontScore: '', textSize: 100, density: 'standard', detail: 'standard', textColor: '', overrides: {} };
  const old = [{ ...base, fontScore: 'Rajdhani', textSize: 90 }];
  const details = ['simple', 'full'].flatMap((detail) => [
    { ...base, detail },
    { ...base, detail, textSize: 80, density: 'compact' },
    { ...base, detail, textSize: 150, density: 'spacious' },
  ]);
  // The Appearance page's other state: a text color in place of the theme's, a changed color badge.
  const picked = [
    { ...base, textColor: '#808080', overrides: { cafe: { death: '#aa2233' } } },
    { ...base, textColor: '#808080', overrides: { cafe: { death: '#aa2233' } }, textSize: 150, density: 'spacious' },
  ];
  for (const window of sizes(['550x340', '1100x680', '1440x900', '2752x1152'])) {
    for (const lang of LANGS) {
      jobs.push(screens(found, window, lang, old));
      jobs.push(screens(found, window, lang, details, ['library-list', 'library-grid', 'favourites', 'recently-deleted']));
      jobs.push(screens(found, window, lang, picked, ['settings-appearance']));
    }
  }
  await pool(jobs);
  assert.deepEqual(found.report(), []);
});

test('the live dashboard fits at every text size and spacing', { timeout: 600_000 }, async () => {
  const found = faults();
  const jobs = [];
  for (const lang of LANGS) {
    for (const textSize of [80, 100, 125, 150]) {
      for (const density of ['compact', 'standard', 'spacious']) {
        // Its own size, and the size a window grows to with the text.
        const f = 0.35 + (0.65 * textSize) / 100;
        for (const [w, h] of [[400, 640], [Math.round(400 * f), Math.round(640 * f)]]) {
          jobs.push(async () => {
            const page = await preview.open({ w, h, lang, dashboard: true, appearance: { textSize, density } });
            const where = `${w}x${h} ${lang} ${textSize}% ${density}`;
            for (const fault of [...(await page.evaluate(probe)), ...page.errors]) found.add(`dashboard: ${fault}`, where);
            await page.context().close();
          });
        }
      }
    }
  }
  await pool(jobs);
  assert.deepEqual(found.report(), []);
});

// From the smallest window up, at zoom 100%, the match view never needs scrolling.
const TALL = ['1100x680', '1280x720', '1366x768', '1440x900', '1707x960', '1920x1080', '2293x960', '2560x1440', '2752x1152', '3440x1440'];

/** Open the usual match in one of the four states of the match view. */
async function openMatch(page, mode) {
  await setAppearance(page, {}, { showApm: mode === 'apm' });
  await go(page, { name: 'session', sessionId: 's0' });
  // The tool buttons: supercut, select for the editor, trim.
  if (mode === 'select') await page.locator('.toolbar .tools .icon-btn').nth(1).click();
  if (mode === 'trim') await page.locator('.toolbar .tools .icon-btn').nth(2).click();
  if (mode === 'trim' || mode === 'select') {
    await settle(page, 50);
    assert.equal(await page.locator('.trim-bar').count(), 1, `${mode} did not open`);
  }
}

test('the match view shows controls, filters and timeline without scrolling', { timeout: 3_600_000 }, async () => {
  const found = faults();
  const jobs = [];
  let cases = 0;
  for (const window of sizes(TALL)) {
    for (const lang of LANGS) {
      for (const full of [false, true]) {
        jobs.push(async () => {
          const [w, h] = size(window);
          const page = await preview.open({ w, h, lang, full });
          for (const mode of ['view', 'apm', 'trim', 'select']) {
            for (const density of ['compact', 'standard', 'spacious']) {
              for (const textSize of [80, 100, 125, 150]) {
                await setAppearance(page, { density, textSize });
                await openMatch(page, mode);
                const { bad, over } = await page.evaluate(hidden);
                cases++;
                for (const fault of bad) found.add(`${full ? 'every kind of event' : 'usual match'}, ${mode}: ${fault}`, `${window} ${lang} ${textSize}% ${density} (${over}px)`);
              }
            }
          }
          await page.context().close();
        });
      }
    }
  }
  const expected = jobs.length * 48;
  await pool(jobs);
  assert.equal(cases, expected);
  assert.deepEqual(found.report(), []);
});

test('the height check fails on the layout before the height rule', async () => {
  const page = await preview.open({ w: 1100, h: 680, full: true, appearance: { textSize: 150, density: 'spacious' } });
  // As it was: the video takes its natural height and only shrinks along with everything else.
  await page.addStyleTag({
    content: `.stage { overflow: visible !important; }
      .stage > * { flex: 0 1 auto !important; }
      .stage > .video { flex: 0 1 calc(100cqw / var(--ar) + 44px) !important; max-height: none !important; }`,
  });
  await openMatch(page, 'view');
  const { bad } = await page.evaluate(hidden);
  assert.ok(bad.includes('hidden timeline'), `expected a hidden timeline, got ${JSON.stringify(bad)}`);
  await page.context().close();
});

/** The open supercut panel: what of the summary and the button cannot be seen, before and after
 *  the choices are scrolled to their end, and whether the last slider can then be reached. */
const supercutFold = () => {
  const pop = document.querySelector('.pop');
  const seen = (e) => {
    const r = e.getBoundingClientRect();
    const p = pop.getBoundingClientRect();
    return r.top >= p.top && r.bottom <= Math.min(p.bottom, innerHeight) + 1 && e.contains(document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2));
  };
  const parts = { button: pop.querySelector('.btn.primary'), summary: [...pop.querySelectorAll('p')].at(-1) };
  const bad = [];
  const check = (when) => Object.entries(parts).forEach(([name, e]) => e && !seen(e) && bad.push(`${name} out of view ${when}`));
  check('on opening');
  for (const e of [pop, ...pop.querySelectorAll('*')]) e.scrollTop = e.scrollHeight;
  check('after scrolling');
  if (!seen([...pop.querySelectorAll('input[type=range]')].at(-1))) bad.push('last slider cannot be reached');
  return bad;
};

test('the supercut panel keeps its summary and button in view while the choices scroll', { timeout: 1_800_000 }, async () => {
  const found = faults();
  const jobs = [];
  for (const window of sizes(TALL)) {
    for (const lang of LANGS) {
      jobs.push(async () => {
        const [w, h] = size(window);
        const page = await preview.open({ w, h, lang, full: true });
        for (const [screen, opener] of [['library-list', '.find .pop-root > button'], ['match', '.toolbar .pop-root > button']]) {
          for (const density of ['compact', 'standard', 'spacious']) {
            for (const textSize of [80, 100, 125, 150]) {
              await setAppearance(page, { density, textSize });
              await show(page, screen);
              await page.locator(opener).first().click();
              await settle(page, 50);
              for (const fault of await page.evaluate(supercutFold)) found.add(`${screen}: ${fault}`, `${window} ${lang} ${textSize}% ${density}`);
            }
          }
        }
        for (const error of page.errors) found.add(`page error: ${error}`, `${window} ${lang}`);
        await page.context().close();
      });
    }
  }
  await pool(jobs);
  assert.deepEqual(found.report(), []);
});

test('under 540 px of height the whole supercut panel scrolls as one and the button can be reached', { timeout: 1_800_000 }, async () => {
  const found = faults();
  const jobs = [];
  for (const window of sizes(['550x340', '720x450', '960x539'])) {
    for (const lang of LANGS) {
      jobs.push(async () => {
        const [w, h] = size(window);
        const page = await preview.open({ w, h, lang, full: true });
        for (const [screen, opener] of [['library-list', '.find .pop-root > button'], ['match', '.toolbar .pop-root > button']]) {
          for (const density of ['compact', 'standard', 'spacious']) {
            for (const textSize of [80, 100, 125, 150]) {
              await setAppearance(page, { density, textSize });
              await show(page, screen);
              await page.locator(opener).first().click();
              await settle(page, 50);
              const bad = await page.evaluate(() => {
                const pop = document.querySelector('.pop');
                const bad = [];
                // Nothing inside the panel scrolls on its own, so there is one thing to scroll.
                for (const e of pop.querySelectorAll('*')) if (/auto|scroll/.test(getComputedStyle(e).overflowY) && e.scrollHeight > e.clientHeight + 1) bad.push(`.${e.classList[0]} scrolls on its own`);
                if (getComputedStyle(pop.querySelector('.pop-foot')).borderTopWidth !== '0px') bad.push('the foot has a line');
                for (const [name, e] of [['button', pop.querySelector('.btn.primary')], ['last slider', [...pop.querySelectorAll('input[type=range]')].at(-1)]]) {
                  e.scrollIntoView({ block: 'nearest' });
                  const r = e.getBoundingClientRect();
                  const p = pop.getBoundingClientRect();
                  if (!(r.top >= Math.max(0, p.top) && r.bottom <= Math.min(p.bottom, innerHeight) + 1 && e.contains(document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2))))
                    bad.push(`${name} cannot be scrolled into view`);
                }
                return bad;
              });
              for (const fault of bad) found.add(`${screen}: ${fault}`, `${window} ${lang} ${textSize}% ${density}`);
            }
          }
        }
        for (const error of page.errors) found.add(`page error: ${error}`, `${window} ${lang}`);
        await page.context().close();
      });
    }
  }
  await pool(jobs);
  assert.deepEqual(found.report(), []);
});

test('under 540 px of height the library scrolls as one page, tabs included', { timeout: 600_000 }, async () => {
  const found = faults();
  const jobs = [];
  for (const window of ['550x340', '720x450', '960x539', '960x540', '1100x680']) {
    for (const [textSize, density] of [[100, 'standard'], [150, 'spacious']]) {
      jobs.push(async () => {
        const [w, h] = size(window);
        const page = await preview.open({ w, h, appearance: { textSize, density } });
        for (const name of ['library-list', 'library-grid', 'favourites', 'recently-deleted']) {
          await show(page, name);
          const got = await page.evaluate(() => {
            const all = [...document.querySelectorAll('.lib, .lib *')];
            const scroller = all.find((e) => /auto|scroll/.test(getComputedStyle(e).overflowY) && e.scrollHeight > e.clientHeight + 2);
            if (!scroller) return null;
            const tabs = document.querySelector('.lib .tabs');
            const before = tabs.getBoundingClientRect().top;
            scroller.scrollTop = 200;
            const moved = before - tabs.getBoundingClientRect().top;
            scroller.scrollTop = 0;
            return { moved, visible: scroller.clientHeight, view: document.querySelector('.lib').clientHeight };
          });
          const where = `${window} ${textSize}% ${density}`;
          if (!got) continue;
          if (h < 540 && !(got.moved > 0 && got.visible >= got.view - 2)) found.add(`${name}: tabs stay put, the list has ${got.visible} of ${got.view} px`, where);
          if (h >= 540 && got.moved !== 0) found.add(`${name}: the tabs scroll away`, where);
        }
        await page.context().close();
      });
    }
  }
  await pool(jobs);
  assert.deepEqual(found.report(), []);
});

// Both sliders move what is under the pointer, so applying while dragging made the value jump.
test('library rows keep Length and Size right of the dashed divider and the tags left of it', { timeout: 600_000 }, async () => {
  const looks = [{ fontScore: 'Rajdhani', textSize: 90, density: 'standard', detail: 'standard' }]; // the old look
  for (const textSize of [80, 100, 125, 150])
    for (const density of ['compact', 'standard', 'spacious'])
      for (const detail of ['simple', 'standard', 'full']) looks.push({ fontScore: '', textSize, density, detail });
  let cut = 0, measured = 0;
  for (const lang of ['en', 'zh-CN']) {
    const page = await preview.open({ lang, full: true });
    await page.addStyleTag({ content: '*, *::before, *::after { transition: none !important }' });
    await page.evaluate(async () => {
      const S = await import('/src/lib/state.svelte.ts');
      const seen = new Set();
      for (const r of S.app.library.recordings) {
        r.duration = 3765; // 1:02:45
        r.size = seen.has(r.sessionId) ? 0 : 12.4 * 1024 ** 3;
        seen.add(r.sessionId);
      }
    });
    await go(page, { name: 'library', tab: 'sessions' });
    for (const look of looks) {
      await setAppearance(page, look, { libraryView: 'table' });
      // 810, 990 and 1210 are widths where a tag used to run across the divider.
      for (const width of [720, 810, 960, 990, 1100, 1200, 1210, 1440]) {
        await page.setViewportSize({ width, height: 900 });
        await page.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))));
        const got = await page.evaluate(() => {
          const bad = [];
          let rows = 0, cut = 0;
          for (const row of document.querySelectorAll('.table .row')) {
            const rcpt = row.querySelector('.r-rcpt');
            const tags = [...row.querySelectorAll('.tag')].filter((e) => e.checkVisibility());
            // Narrow lists drop the receipt, and the tags with it.
            if (!rcpt.checkVisibility()) {
              if (tags.length) bad.push('tags without a receipt');
              continue;
            }
            rows++;
            const holder = row.querySelector('.r-tags');
            if (holder?.checkVisibility() && holder.clientWidth >= 40 && holder.querySelector('.tag') && !tags.length) bad.push(`tags hidden in ${holder.clientWidth}px`);
            const line = rcpt.getBoundingClientRect().left;
            const walk = document.createTreeWalker(rcpt, NodeFilter.SHOW_TEXT);
            for (let n; (n = walk.nextNode()); ) {
              if (!n.textContent.trim() || !n.parentElement.checkVisibility()) continue;
              const range = document.createRange();
              range.selectNodeContents(n);
              const r = range.getBoundingClientRect();
              if (r.left < line + 0.5 || r.right > row.getBoundingClientRect().right) bad.push(`${n.textContent} is not right of the divider`);
            }
            for (const tag of tags) {
              const box = tag.getBoundingClientRect(), icon = tag.querySelector('svg').getBoundingClientRect(), text = tag.querySelector('span');
              if (box.right > line + 0.5) bad.push(`tag ${tag.title} passes the divider by ${box.right - line}px`);
              if (icon.right > box.right + 0.5) bad.push(`tag ${tag.title} cuts its icon`);
              if (text && text.scrollWidth > text.clientWidth) cut++;
            }
          }
          return { rows, cut, bad };
        });
        const where = `${lang} ${look.textSize}% ${look.density} ${look.detail} ${width}px`;
        assert.deepEqual(got.bad, [], where);
        cut += got.cut;
        measured += got.rows;
      }
    }
    assert.deepEqual(page.errors, []);
    await page.context().close();
  }
  assert.ok(measured > 0, 'no rows measured');
  assert.ok(cut > 0, 'no width shortened a tag');
});

test("the library header's tabs and toolbar never overlap", { timeout: 600_000 }, async () => {
  const looks = [[80, 'standard'], [80, 'spacious'], [100, 'standard'], [100, 'spacious'], [125, 'spacious']].map(([textSize, density]) => ({ fontScore: '', textSize, density }));
  looks.push({ fontScore: 'Rajdhani', textSize: 90, density: 'standard' }); // the old look
  const lines = [0, 0];
  for (const lang of LANGS) {
    const page = await preview.open({ lang });
    await page.addStyleTag({ content: '*, *::before, *::after { transition: none !important }' });
    // A ResizeObserver loop reaches the window as an error, not the page as an exception.
    await page.evaluate(() => addEventListener('error', (e) => (window.failed ??= []).push(e.message)));
    await go(page, { name: 'library', tab: 'sessions' });
    for (const look of looks) {
      await setAppearance(page, look);
      // Up to 710 the toolbar's own line used to be too short for every control.
      for (const width of [550, 570, 590, 610, 630, 710, 810, 850, 990, 1090, 1290, 1440]) {
        await page.setViewportSize({ width, height: 660 });
        await settle(page, 30);
        const got = await page.evaluate(() => {
          const boxes = [...document.querySelectorAll('.head button, .head input, .head select')]
            .filter((e) => !e.closest('.pop') && e.checkVisibility())
            .map((e) => ({ name: e.getAttribute('aria-label') || e.textContent.trim(), ...e.getBoundingClientRect().toJSON() }));
          // The tabs scroll sideways in the narrowest lists; nothing else may leave the window.
          const overlaps = [...document.querySelectorAll('.find button, .find input, .find select')]
            .filter((e) => !e.closest('.pop') && e.checkVisibility() && (e.getBoundingClientRect().left < -0.5 || e.getBoundingClientRect().right > innerWidth + 0.5))
            .map((e) => `${e.getAttribute('aria-label') || e.textContent.trim()} is cut off`);
          boxes.forEach((a, i) => {
            for (const b of boxes.slice(i + 1))
              if (Math.min(a.right, b.right) - Math.max(a.left, b.left) > 0.5 && Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top) > 0.5) overlaps.push(`${a.name} / ${b.name}`);
          });
          return { overlaps, two: document.querySelector('.find').getBoundingClientRect().top >= document.querySelector('.tabs').getBoundingClientRect().bottom - 0.5 };
        });
        assert.deepEqual(got.overlaps, [], `${lang} ${look.textSize}% ${look.density} ${width}px`);
        lines[+got.two]++;
      }
    }
    assert.deepEqual([page.errors, await page.evaluate(() => window.failed ?? [])], [[], []], lang);
    await page.context().close();
  }
  assert.ok(lines[0] && lines[1], 'both one and two lines were measured');

  // Wrapped above 62em: Montage and Import sit at the left and their panels stay inside the window.
  const page = await preview.open({ lang: 'en', w: 990, h: 660 });
  await setAppearance(page, { textSize: 100, density: 'spacious' });
  for (const nth of [0, 1]) {
    await go(page, { name: 'library', tab: 'sessions' });
    const button = page.locator(`.find .pop-root > button >> nth=${nth}`);
    await button.click();
    await settle(page);
    const [b, pop] = [await button.boundingBox(), await page.locator('.find .pop').boundingBox()];
    const tabs = await page.locator('.tabs').boundingBox();
    assert.ok(b.y >= tabs.y + tabs.height - 0.5, 'the toolbar is on its own line');
    assert.ok(pop.x >= 0 && pop.y >= 0 && pop.x + pop.width <= 990 && pop.y + pop.height <= 660, `panel ${nth}: ${JSON.stringify(pop)}`);
    assert.ok(Math.abs(pop.x - b.x) < 1, `panel ${nth} does not open rightwards: ${pop.x} against ${b.x}`);
  }
  assert.deepEqual(page.errors, []);
  await page.context().close();
});

test('Text size and Zoom apply on release; keys, clicks and buttons apply at once', async () => {
  const page = await preview.open();
  await show(page, 'settings-appearance');
  const sliders = [
    { name: '文字大小', min: 80, max: 150, key: 'textSize', buttons: ['放大文字', '缩小文字'] },
    { name: '整体缩放', min: 50, max: 200, key: 'zoom', buttons: ['放大', '缩小'] },
  ];
  for (const { name, min, max, key, buttons } of sliders) {
    const slider = page.getByRole('slider', { name, exact: true });
    const shown = async () => Number(await slider.inputValue());
    const applied = () => page.evaluate(async (key) => {
      const S = await import('/src/lib/state.svelte.ts');
      return key === 'zoom' ? S.app.settings.ui.zoom : S.app.settings.appearance.textSize;
    }, key);
    const agree = async (where) => {
      await settle(page, 20);
      const v = await applied();
      assert.equal(await shown(), v, where);
      assert.equal(await slider.locator('+ .val').textContent(), `${v}%`, where);
      return v;
    };
    /** Where the pointer is on `v`: the knob is 14 px wide. */
    const at = async (v) => {
      await slider.scrollIntoViewIfNeeded();
      const b = await slider.boundingBox();
      return [b.x + 7 + (b.width - 14) * ((v - min) / (max - min)), b.y + b.height / 2];
    };

    for (const dir of [1, -1]) {
      const start = await applied();
      let [x, y] = await at(start);
      await page.mouse.move(x, y);
      await page.mouse.down();
      let last = start;
      for (let i = 0; i < 30; i++) {
        x += 2 * dir;
        await page.mouse.move(x, y);
        await page.waitForTimeout(15);
        const v = await shown();
        assert.ok((v - last) * dir >= 0, `${name}: went back from ${last} to ${v}`);
        assert.equal(await slider.locator('+ .val').textContent(), `${v}%`);
        assert.equal(await applied(), start, `${name}: applied during the drag`);
        last = v;
      }
      await page.mouse.up();
      assert.notEqual(last, start, `${name}: the drag did not move`);
      assert.equal(await agree(`${name} after release`), last);
    }

    let before = await applied();
    const changed = async (what) => {
      const v = await agree(`${name}, ${what}`);
      assert.notEqual(v, before, `${name}, ${what}: nothing was applied`);
      before = v;
    };
    await slider.focus();
    for (const k of ['ArrowRight', 'ArrowLeft', 'PageUp', 'PageDown', 'Home', 'End']) {
      await page.keyboard.press(k);
      await changed(k);
    }
    await page.mouse.click(...(await at(min + (max - min) / 4)));
    await changed('a click on the track');
    for (const button of buttons) {
      await page.getByRole('button', { name: button, exact: true }).click();
      await changed(button);
    }

    // Dragged away and back: no change event, and a later change from outside still shows.
    const [x, y] = await at(before);
    await page.mouse.move(x, y);
    await page.mouse.down();
    await page.mouse.move(x + 40, y);
    await page.mouse.move(x, y);
    await page.mouse.up();
    assert.equal(await agree(`${name}, dragged back`), before);
    await page.getByRole('button', { name: '重置文字和布局' }).click();
    assert.equal(await agree(`${name}, after Reset`), 100);
  }
  await page.getByRole('button', { name: '使用旧外观' }).click();
  await settle(page, 20);
  assert.equal(await page.getByRole('slider', { name: '文字大小', exact: true }).inputValue(), '90');
  await page.keyboard.down('Control');
  await page.mouse.wheel(0, -120);
  await page.keyboard.up('Control');
  await settle(page, 20);
  assert.equal(await page.getByRole('slider', { name: '整体缩放', exact: true }).inputValue(), '110');
  assert.deepEqual(page.errors, []);
  await page.context().close();
});

test('"Use the old look" changes four settings and "Reset text and layout" brings every one back', async () => {
  const appearance = { theme: 'rose-pine-moon', fontUi: 'Verdana', textSize: 120, textColor: 'warm', density: 'spacious', detail: 'full', corners: 'round', uiScale: 125 };
  const page = await preview.open({ appearance, ui: { zoom: 150 } });
  await show(page, 'settings-appearance');
  const state = () => page.evaluate(async () => {
    const S = await import('/src/lib/state.svelte.ts');
    const { windowBg, ...a } = JSON.parse(JSON.stringify(S.app.settings.appearance));
    return { ...a, zoom: S.app.settings.ui.zoom };
  });
  const old = page.getByRole('button', { name: '使用旧外观' });
  const reset = page.getByRole('button', { name: '重置文字和布局' });
  const before = await state();
  // Reset is only there when there is something to reset. It stands left of the old look, which ends
  // the heading's line either way, so coming or going does not move that one.
  const fromEnd = () => old.evaluate((e) => e.closest('.sec-head').getBoundingClientRect().right - e.getBoundingClientRect().right);
  assert.ok((await reset.boundingBox()).x < (await old.boundingBox()).x, 'reset is not left of the old look');
  assert.equal(await fromEnd(), 0);
  await old.click();
  const after = await state();
  assert.deepEqual(Object.fromEntries(Object.entries(after).filter(([k, v]) => JSON.stringify(v) !== JSON.stringify(before[k]))), { fontUi: '', fontScore: 'Rajdhani', textSize: 90, density: 'standard' });
  assert.ok(await old.isDisabled(), 'the old look is offered while it is on');
  await reset.click();
  assert.deepEqual(await state(), { ...before, fontUi: '', fontScore: '', textSize: 100, textColor: '', density: 'standard', detail: 'standard', corners: 'default', uiScale: 100, zoom: 100 });
  assert.equal(await reset.count(), 0, 'reset is offered when everything is at its default');
  assert.equal(await fromEnd(), 0, 'the old look moved');
  assert.deepEqual(page.errors, []);
  await page.context().close();
});

test('the settings pages hold every control of before, each once, writing the same setting', { timeout: 1_800_000 }, async () => {
  // Read from the pages as they were before they were regrouped.
  const before = JSON.parse(fs.readFileSync(new URL('./fixtures/settings-controls.json', import.meta.url), 'utf8'));
  const after = await settingsControls(preview, SETTINGS_PAGES);
  for (const [state, got] of Object.entries(after)) {
    const [platform] = state.split(' ');
    const want = { ...before[platform], ...before.modes[state] };
    // The Games page is gone: its two "Game settings" buttons led to pages that the list shows, and
    // the Teamfight Tactics switch stood there as well as on its own page.
    for (const name of Object.keys(want)) if (name.startsWith('Game settings · ')) delete want[name];
    if (platform === 'windows') want['Automatically record Teamfight Tactics -> games.tft.enabled'] = 1;
    // New since then: the low-space settings and the notification switches. "Then" only asks
    // about its first other choice, deleting.
    Object.assign(want, {
      'Warn me when there is room for -> storage.lowSpaceMatches': 1,
      'Then -> on screen only': 1,
      'Show notifications -> notifications.enabled': 1,
      'Low disk space -> notifications.lowSpace': 1,
    });
    // "Media folder" is now "Recording folders", with a button to add one.
    delete want['Media folder -> on screen only'];
    Object.assign(want, { 'Recording folders -> on screen only': 1, 'Add folder -> plugin:dialog|open add_folder': 1 });
    assert.deepEqual(got, want, state);
  }
  assert.equal(Object.keys(after).length, 8);
});

test('running low: the banner, the popover, the dialog and the new settings fit', { timeout: 1_800_000 }, async () => {
  const found = faults();
  const jobs = [];
  for (const window of sizes(['550x340', '733x453', '853x533', '1100x680', '1280x800'])) {
    for (const lang of LANGS) {
      for (const room of [4, 0]) {
        jobs.push(async () => {
          const [w, h] = size(window);
          const page = await preview.open({ w, h, lang, room });
          const where = `${window} ${lang} room ${room}`;
          for (const name of ['library-list', 'settings-storage', 'settings-general', 'panel-disk']) {
            await show(page, name);
            assert.equal(await page.locator('.banner [aria-label]').count(), 1, `no banner: ${where}`);
            for (const fault of await page.evaluate(probe)) found.add(`${name}: ${fault}`, where);
          }
          await show(page, 'library-list');
          await page.locator('.banner .btn.primary').click();
          await settle(page);
          for (const fault of await page.evaluate(() => {
            const dialog = document.querySelector('dialog[open]');
            const r = dialog.getBoundingClientRect();
            const bad = [...dialog.querySelectorAll('li, li span, li b, button, p, h2')].filter((e) => e.checkVisibility() && e.scrollWidth > e.clientWidth + 1 && e.clientWidth > 0).map((e) => 'text cut in ' + e.textContent.trim().slice(0, 20));
            if (r.left < 0 || r.right > innerWidth || r.top < 0 || r.bottom > innerHeight) bad.push('dialog off screen');
            if (dialog.querySelectorAll('li').length !== 6) bad.push(`${dialog.querySelectorAll('li').length} rows`);
            return bad;
          })) found.add(`dialog: ${fault}`, where);
          for (const error of page.errors) found.add(`page error: ${error}`, where);
          await page.context().close();
        });
      }
    }
  }
  await pool(jobs);
  assert.deepEqual(found.report(), []);
});

test('"Make room" changes a setting with a way back, and deleting is asked about first', async () => {
  const page = await preview.open({ lang: 'en', room: 1 });
  const storage = () => page.evaluate(async () => {
    const s = (await import('/src/lib/state.svelte.ts')).app.settings;
    return [s.storage.whenLow, s.video.fps, s.video.bitrateKbps];
  });
  const before = await storage();
  // Settings: choosing to delete asks, and cancelling leaves the list as it was.
  await go(page, { name: 'settings', page: 'storage' });
  const then = page.getByRole('combobox', { name: 'Then' });
  await then.selectOption('deleteOldest');
  await page.locator('dialog[open]').getByRole('button', { name: 'Cancel' }).click();
  assert.equal(await then.inputValue(), 'warn');
  assert.deepEqual(await storage(), before);
  // Confirmed, the list shows it; changed from elsewhere, the list follows.
  await then.selectOption('deleteOldest');
  await page.locator('dialog[open]').getByRole('button', { name: 'Delete automatically' }).click();
  await settle(page);
  assert.equal(await then.inputValue(), 'deleteOldest');
  await page.evaluate(async () => (await import('/src/lib/state.svelte.ts')).updateSettings((s) => (s.storage.whenLow = 'warn')));
  await settle(page);
  assert.equal(await then.inputValue(), 'warn');
  await page.locator('.banner .btn.primary').click();
  const dialog = page.locator('dialog[open]').first();
  await dialog.locator('li', { hasText: 'Record smaller files' }).getByRole('button').click();
  assert.deepEqual(await storage(), ['warn', 30, 5000]);
  // The row has nothing left to do, and "Undo" can be clicked over the dialog.
  assert.equal(await dialog.locator('li', { hasText: 'Record smaller files' }).count(), 0);
  await dialog.getByRole('button', { name: 'Undo' }).click();
  assert.deepEqual(await storage(), before);
  await dialog.locator('li', { hasText: 'Delete old matches' }).getByRole('button').click();
  await settle(page);
  assert.equal(await page.locator('dialog[open]').count(), 0);
  assert.equal(await page.locator('.selbar').count(), 1, 'the library is not in selection mode');
  // Closed, the banner stays away.
  await page.locator('.banner').getByRole('button', { name: 'Close' }).click();
  assert.equal(await page.locator('.banner').count(), 0);
  assert.deepEqual(page.errors, []);
  await page.context().close();
});

test('the retention line and the storage note say when matches are deleted', async () => {
  const page = await preview.open({ lang: 'en' });
  for (const [patch, line, note] of [
    [{ whenLow: 'warn', mode: 'manual', ageLimitEnabled: false }, 'Keeping everything', 1],
    [{ whenLow: 'deleteOldest' }, 'Keeping matches until space runs low', 0],
    [{ mode: 'auto', limitGb: 500 }, 'Keeping up to 500 GB, until space runs low', 0],
    [{ whenLow: 'warn' }, 'Keeping up to 500 GB', 0],
  ]) {
    await page.evaluate(async (patch) => (await import('/src/lib/state.svelte.ts')).updateSettings((s) => Object.assign(s.storage, patch)), patch);
    await go(page, { name: 'library', tab: 'sessions' });
    assert.equal(await page.locator('button.link', { hasText: line + ' · ' }).count(), 1, line);
    await go(page, { name: 'settings', page: 'storage' });
    assert.equal(await page.getByText('Nothing is removed automatically right now.').count(), note, line);
  }
  assert.deepEqual(page.errors, []);
  await page.context().close();
});

test('the license page shows its texts, each in a box of its own that the keyboard scrolls', { timeout: 600_000 }, async () => {
  const found = faults();
  const jobs = [];
  // The usual window, and the smallest one at 200% zoom.
  for (const window of sizes(['1100x680', '550x340'])) {
    for (const lang of ['en', 'zh-CN', 'ru']) {
      jobs.push(async () => {
        const [w, h] = size(window);
        const page = await preview.open({ w, h, lang });
        const where = `${window} ${lang}`;
        await go(page, { name: 'settings', page: 'licenses' });
        assert.equal(await page.locator('details[open]').count(), 0, where);
        assert.match(await page.locator('.riot[lang=en]').textContent(), /^Matt Game Recorder was created under Riot Games' "Legal Jibber Jabber" policy/);
        for (const [i, expected] of [/^MIT License[^]*Matt Cui Consulting Inc\./, /^FFmpeg[^]*GNU GENERAL PUBLIC LICENSE/, /@fontsource\/rajdhani/].entries()) {
          // Enter on the entry opens it, as a click does.
          await page.locator('summary').nth(i).press('Enter');
          const pre = page.locator('pre').nth(i);
          await pre.filter({ hasText: expected }).waitFor();
          await page.keyboard.press('Tab');
          assert.ok(await pre.evaluate((e) => e === document.activeElement), `${where}: Tab does not reach text ${i}`);
          const box = await pre.evaluate((e) => ({ h: e.getBoundingClientRect().height, scrolls: e.scrollHeight > e.clientHeight, sideways: e.scrollWidth > e.clientWidth, select: getComputedStyle(e).userSelect }));
          assert.ok(box.h <= h / 2 + 1 && box.scrolls && !box.sideways && box.select === 'text', `${where}, text ${i}: ${JSON.stringify(box)}`);
        }
        await settle(page);
        for (const fault of await page.evaluate(probe)) found.add(`licenses open: ${fault}`, where);
        assert.deepEqual(page.errors, [], where);
        await page.context().close();
      });
    }
  }
  await pool(jobs);
  assert.deepEqual(found.report(), []);
});

test('every old settings page lands on the page that took it over', async () => {
  const page = await preview.open({ lang: 'en' });
  const shown = async (id) => {
    await go(page, { name: 'settings', page: id });
    return page.evaluate(() => [document.querySelector('.settings-page h1').textContent, document.querySelector('.snav button.on')?.textContent]);
  };
  for (const [old, now] of [['games', 'lol'], ['language', 'general'], ['updates', 'general'], ['notifications', 'general']]) assert.deepEqual(await shown(old), await shown(now), old);
  // The gear in the side rail.
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  assert.equal(await page.locator('.settings-page h1').textContent(), 'General');
  assert.deepEqual(page.errors, []);
  await page.context().close();
});

test('in a stacked row the label stands nearer to its own control than to the control above', { timeout: 120_000 }, async () => {
  const page = await preview.open({ w: 960, h: 600, appearance: { followSystem: true } });
  for (const id of ['lol', 'appearance']) {
    await go(page, { name: 'settings', page: id });
    const rows = await page.evaluate(() => {
      const controls = [...document.querySelectorAll('.settings-page :is(button, input, select)')].filter((c) => c.checkVisibility());
      return [...document.querySelectorAll('.settings-page .row')].flatMap((row) => {
        const label = row.firstElementChild.getBoundingClientRect();
        const own = Math.min(...controls.filter((c) => row.contains(c)).map((c) => c.getBoundingClientRect().top));
        if (!(own >= label.bottom - 1) || own === Infinity) return [];
        const above = Math.max(...controls.map((c) => c.getBoundingClientRect().bottom).filter((bottom) => bottom <= label.top + 1));
        return [{ row: row.textContent.trim().slice(0, 30), joined: row.matches('.tail, .sub'), own: own - label.bottom, above: label.top - above }];
      });
    });
    assert.ok(rows.some((r) => r.joined), `${id}: no stacked row without a line to look at`);
    assert.deepEqual(rows.filter((r) => !(r.own < r.above)), [], id);
  }
  assert.deepEqual(page.errors, []);
  await page.context().close();
});

test('the Tab key reaches every settings control in the order of the page', { timeout: 600_000 }, async () => {
  for (const platform of ['windows', 'macos']) {
    const page = await preview.open({ platform });
    await page.addStyleTag({ content: '*, *::before, *::after { transition: none !important }' });
    // Everything a parent switch can turn on.
    await page.evaluate(async () => {
      const S = await import('/src/lib/state.svelte.ts');
      const s = S.app.settings;
      s.general.discordPresence = true;
      s.video.force169 = true;
      s.webcam.enabled = true;
      s.storage.ageLimitEnabled = true;
      s.games.lol.captureMode = 'highlights';
    });
    for (const id of SETTINGS_PAGES.filter((p) => p !== 'tft' || platform === 'windows')) {
      const where = `${platform} ${id}`;
      await go(page, { name: 'settings', page: id });
      await page.evaluate(() => document.querySelectorAll('details').forEach((d) => (d.open = true)));
      await settle(page, 50);
      const want = await page.evaluate(() => {
        // Of a set of radio buttons the Tab key stops at the chosen one.
        const all = [...document.querySelectorAll('.settings-page :is(button, input, select, summary, pre[tabindex])')].filter((e) => !e.disabled && e.tabIndex >= 0 && e.checkVisibility() && (e.type !== 'radio' || e.checked));
        all.forEach((e, i) => (e.dataset.tab = i));
        document.querySelector('.ver .link').focus();
        return all.length;
      });
      const got = [];
      for (let i = 0; i <= want; i++) {
        await page.keyboard.press('Tab');
        const at = await page.evaluate(() => {
          const e = document.activeElement;
          if (!e.closest('.settings-page')) return null;
          return { tab: Number(e.dataset.tab) };
        });
        if (!at) break;
        got.push(at);
      }
      assert.deepEqual(got.map((g) => g.tab), Array.from({ length: want }, (_, i) => i), where);
      // Each stop is below the one before it, or beside it to the right. Scrolling moves the page
      // under them, so the places are measured once, afterwards.
      const places = await page.evaluate(() => [...document.querySelectorAll('[data-tab]')].sort((a, b) => a.dataset.tab - b.dataset.tab).map((e) => e.getBoundingClientRect().toJSON()));
      places.slice(1).forEach((p, i) => assert.ok(p.top >= places[i].bottom - 1 || p.left >= places[i].right - 1, `${where}: stop ${i + 1} is not after stop ${i}`));
      // Every frame belongs to a section with a name.
      assert.equal(await page.locator('.settings-page .frame').count(), await page.locator('.settings-page section[aria-labelledby] > .frame').count(), where);
    }
    assert.deepEqual(page.errors, []);
    await page.context().close();
  }
});
