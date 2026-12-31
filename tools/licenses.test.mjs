// The committed notices name everything the app ships from npm. Run by `npm test`;
// `node tools/licenses.mjs --check` compares the whole file, crates included.
import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';

test('every dependency and all four bundled fonts are in THIRD-PARTY.txt', () => {
  const text = fs.readFileSync('licenses/THIRD-PARTY.txt', 'utf8');
  for (const name of Object.keys(JSON.parse(fs.readFileSync('package.json', 'utf8')).dependencies)) assert.ok(text.includes(`\n${name} `), name);
  for (const font of ['Rajdhani', 'Chakra Petch', 'Inter', 'Atkinson Hyperlegible Next']) assert.ok(text.includes(`@fontsource${font.startsWith('Inter') || font.startsWith('Atkinson') ? '-variable' : ''}/${font.toLowerCase().replaceAll(' ', '-')} `), font);
});
