// Text size, font and text colour come from the shared variables, so the Appearance settings reach
// everything. This fails on a value written by hand. Run by `npm test`.
import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';

// [file, text the offending line contains, why it may stay]
const EXCEPTIONS = [
  ['components/Timeline.svelte', 'calc(11.5px * var(--k))', 'multikill name grows with its mark, not with the text roles'],
  ['components/Timeline.svelte', 'calc(11px * var(--k))', 'group count grows with its mark, not with the text roles'],
  ['views/Library.svelte', 'calc(14px * var(--sp) + 12px * var(--ik))', 'sizes no text: 1em of the tags column is a pill with its icon, for a container query'],
];

const NAMED =
  'aqua|black|blue|crimson|cyan|fuchsia|gold|gray|green|grey|lime|magenta|maroon|navy|olive|orange|pink|purple|red|silver|teal|tomato|white|yellow';

const RULES = [
  ['font-size', /(?<![-\w])font-size\s*[:=]\s*([^;"}]+)/g, (v) => !/^(var\(--fs-[a-z]+\)|inherit|[\d.]+em)(\s*!important)?$/.test(v)],
  ['font shorthand', /(?<![-\w])font\s*:\s*([^;"]+)/g, (v) => /\dpx/.test(v)],
  ['colour', /(?<![-\w])(?:color|fill)\s*[:=]\s*([^;"}]+)/g, (v) => new RegExp(`#[0-9a-fA-F]{3,8}\\b|\\b(rgb|hsl)a?\\(|(?<![-\\w])(${NAMED})(?![-\\w])`).test(v)],
  ['line-height', /(?<![-\w])line-height\s*[:=]\s*([^;"}]+)/g, (v) => /\dpx/.test(v)],
  ['font-family', /(?<![-\w])font-family\s*[:=]\s*([^;}]+)/g, (v) => !/^(var\(--font-[a-z]+\)|inherit)(\s*!important)?$/.test(v)],
];

const blank = (s) => s.replace(/[^\n]/g, ' ');

/** Every hand-written value in one source file, as "line N: rule: text". */
export function violations(file, source) {
  const out = [];
  const code = source.replace(/\r\n/g, '\n').replace(/\/\*[\s\S]*?\*\/|<!--[\s\S]*?-->/g, blank);
  const lines = code.split('\n');
  const add = (index, rule) => {
    const n = code.slice(0, index).split('\n').length;
    const line = lines[n - 1].trim();
    if (!EXCEPTIONS.some(([f, text]) => file.endsWith(f) && line.includes(text))) out.push(`line ${n}: ${rule}: ${line}`);
  };
  // Style sheets, <style> blocks and style= / style:x= attributes; script objects have `color:` keys too.
  const parts = file.endsWith('.css')
    ? [[0, code]]
    : [...code.matchAll(/<style[^>]*>[\s\S]*?<\/style>|\bstyle="[^"]*"|\bstyle:[-\w]+=(?:"[^"]*"|\{[^}]*\})/g)].map((m) => [m.index, m[0].replace(/^style:([-\w]+)="?/, '$1:')]);
  for (const [start, part] of parts) {
    const offset = part.startsWith('style="') ? 7 : 0;
    for (const [rule, find, bad] of RULES) {
      for (const m of part.slice(offset).matchAll(find)) {
        const value = m[1].trim().replace(/^"|"$/g, '');
        if (!value.startsWith('{') && bad(value)) add(start + offset + m.index, rule);
      }
    }
  }
  // Canvas text is sized in script.
  if (!file.endsWith('.css')) for (const m of code.matchAll(/\.font\s*=\s*[^;\n]*?(?<![}\w.])[\d.]+px/g)) add(m.index, 'canvas font');
  return out;
}

function sources(dir) {
  return fs.readdirSync(dir, { withFileTypes: true }).flatMap((e) => {
    const p = path.join(dir, e.name);
    return e.isDirectory() ? sources(p) : /\.(svelte|ts|css)$/.test(e.name) ? [p.replaceAll('\\', '/')] : [];
  });
}

test('no hand-written text size, font or text colour in src', () => {
  const found = sources('src').flatMap((f) => violations(f, fs.readFileSync(f, 'utf8')).map((v) => `${f} ${v}`));
  assert.deepEqual(found, []);
});

test('every kind of hand-written value is caught', () => {
  const bad = {
    'font-size': '<style>.a { font-size: 13px; }</style>',
    'font shorthand': '<style>.a { font: 600 12px var(--font-ui); }</style>',
    'colour hex': '<style>.a { color: #fff; }</style>',
    'colour rgb': '<style>.a { fill: rgb(0 0 0); }</style>',
    'colour hsl': '<style>.a { color: hsl(0 0% 0%); }</style>',
    'colour named': '<style>.a { color: white; }</style>',
    'colour mixed': '<style>.a { color: color-mix(in oklab, var(--you) 80%, black); }</style>',
    'line-height': '<style>.a { line-height: 20px; }</style>',
    'font-family': '<style>.a { font-family: Rajdhani, sans-serif; }</style>',
    'style attribute': '<div style="font-size:13px">x</div>',
    'style attribute after another': '<div style="left:0;color:red">x</div>',
    'style directive': '<div style:font-size="13px">x</div>',
    'canvas font': '<script>ctx.font = `700 11.5px ${family}`;</script>',
  };
  for (const [name, source] of Object.entries(bad)) assert.equal(violations('src/x.svelte', source).length, 1, name);
  assert.equal(violations('src/x.css', '.a {\n  font-size: 13px;\n}').length, 1, 'style sheet');
  assert.equal(violations('src/x.ts', "el.style.font = '12px serif';").length, 1, 'canvas font in a .ts file');
  const good =
    '<script>const m = { color: "#fff" }; ctx.font = `700 ${size}px ${family}`;</script><div style="color:{c};left:{x}px">x</div>' +
    '<style>.a { font-size: var(--fs-body); line-height: 1.4; font: inherit; color: var(--text); background-color: #000; font-family: var(--font-num); }</style>';
  assert.deepEqual(violations('src/x.svelte', good), []);
});
