// Layout checks in Playwright's headless shell with made-up matches. `npm run test:layout`.
import test, { after, before } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import { go, setAppearance, startPreview } from './preview.mjs';

let preview;
before(async () => (preview = await startPreview()));
after(() => preview?.close());

// The made-up data has no champion list; the recorded groups use these names.
const ZH = { ahri: '阿狸', jinx: '金克丝', garen: '盖伦', leesin: '李青', lux: '拉克丝', thresh: '锤石', yasuo: '亚索', missfortune: '厄运小姐', kogmaw: '克格莫', orianna: '奥莉安娜' };

// Which moments 1.2.7 put together, per match and timeline width.
const GROUPS = JSON.parse(fs.readFileSync(new URL('./fixtures/timeline-groups-1.2.7.json', import.meta.url), 'utf8'));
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
