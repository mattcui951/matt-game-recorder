// Writes licenses/THIRD-PARTY.txt: the licence texts of the npm packages, fonts and Rust crates the
// app ships. `--check` writes nothing and fails when the committed file is out of date.
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = fileURLToPath(new URL('..', import.meta.url));
const OUT = path.join(ROOT, 'licenses/THIRD-PARTY.txt');
const TARGETS = ['x86_64-pc-windows-msvc', 'aarch64-apple-darwin', 'x86_64-apple-darwin'];
// The webview2-com-sys crate links Microsoft's loader and ships no text for it. The texts in
// tools/license-texts/ are from the NuGet package this crate version was made from.
const WEBVIEW2_CRATE = '0.39.1';
const WEBVIEW2_PACKAGE = '1.0.3800.47';

const json = (file) => JSON.parse(fs.readFileSync(file, 'utf8'));
// Code-unit order, the same on every system.
const order = (a, b) => (a < b ? -1 : a > b ? 1 : 0);
const byName = (a, b) => order(a.name, b.name) || order(a.version, b.version);
const clean = (text) => text.replace(/^﻿/, '').split(/\r?\n/).map((l) => l.trimEnd()).join('\n').replace(/^\n+|\n+$/g, '');

function npmPackages() {
  const found = new Map();
  const visit = (name, from) => {
    // As Node resolves it: the nearest node_modules that has the package.
    let dir = from;
    while (!fs.existsSync(path.join(dir, 'node_modules', name, 'package.json'))) {
      if (dir === path.dirname(dir)) throw new Error(`${name} is not installed: run npm ci`);
      dir = path.dirname(dir);
    }
    const home = path.join(dir, 'node_modules', name);
    if (found.has(home)) return;
    const p = json(path.join(home, 'package.json'));
    const url = (p.repository?.url ?? p.repository ?? p.homepage ?? `https://www.npmjs.com/package/${p.name}`)
      .replace(/^git\+/, '').replace(/^git:\/\//, 'https://').replace(/\.git$/, '').replace(/^github:/, '').replace(/^(?=[\w-]+\/[\w.-]+$)/, 'https://github.com/');
    found.set(home, {
      name: p.name,
      version: p.version,
      license: p.license ?? p.licenses?.map((l) => l.type).join(' OR '),
      url,
      authors: [p.author, ...(p.contributors ?? [])].filter(Boolean).map((a) => (typeof a === 'string' ? a : a.name)),
      dir: home,
    });
    for (const dep of Object.keys(p.dependencies ?? {})) visit(dep, home);
  };
  for (const name of [...Object.keys(json(path.join(ROOT, 'package.json')).dependencies), 'svelte']) visit(name, ROOT);
  return [...found.values()].sort(byName);
}

/** Crates linked into the app on any platform: normal dependencies only. */
function crates() {
  const found = new Map();
  for (const target of TARGETS) {
    const meta = JSON.parse(execFileSync('cargo', ['metadata', '--format-version', '1', '--locked', '--filter-platform', target, '--manifest-path', path.join(ROOT, 'src-tauri/Cargo.toml')], { encoding: 'utf8', maxBuffer: 1 << 28 }));
    const nodes = new Map(meta.resolve.nodes.map((n) => [n.id, n]));
    const seen = new Set([meta.resolve.root]);
    for (const id of seen) for (const d of nodes.get(id).deps) if (d.dep_kinds.some((k) => k.kind === null)) seen.add(d.pkg);
    seen.delete(meta.resolve.root);
    for (const p of meta.packages.filter((p) => seen.has(p.id))) {
      found.set(p.id, {
        name: p.name,
        version: p.version,
        license: p.license,
        licenseFile: p.license_file,
        url: p.repository ?? p.homepage ?? `https://crates.io/crates/${p.name}`,
        authors: p.authors,
        dir: path.dirname(p.manifest_path),
      });
    }
  }
  return [...found.values()].sort(byName);
}

/** The package's licence, copying, copyright, unlicense and notice files, as [name, text]. */
function licenseFiles(pkg) {
  const wanted = /^(licen[cs]e|copying|copyright|unlicense|notice)/i;
  const names = fs.readdirSync(pkg.dir, { withFileTypes: true }).filter((e) => wanted.test(e.name)).flatMap((e) =>
    e.isDirectory() ? fs.readdirSync(path.join(pkg.dir, e.name)).map((f) => `${e.name}/${f}`) : [e.name]);
  if (pkg.licenseFile && !names.includes(pkg.licenseFile)) names.push(pkg.licenseFile);
  return names.filter((n) => !/\.(rs|js|ts|json)$/.test(n)).sort(order).map((n) => [n, clean(fs.readFileSync(path.join(pkg.dir, n), 'utf8'))]);
}

/** The top-level AND terms of an SPDX expression, each as its OR choices. */
function terms(expression) {
  const out = [];
  let depth = 0;
  let term = '';
  for (const word of expression.replace(/\//g, ' OR ').split(/(\(|\)|\s+)/)) {
    if (word === '(') depth++;
    if (word === ')') depth--;
    if (word === 'AND' && depth === 0) {
      out.push(term);
      term = '';
    } else term += word;
  }
  out.push(term);
  return out.map((t) => t.replace(/[()]/g, ' ').split(/\s+OR\s+/).map((c) => c.trim()));
}

const isMit = ([name, text]) => /mit/i.test(name) || (/Permission is hereby granted, free of charge/.test(text) && !/Apache License|OPEN FONT LICENSE/i.test(text));

/** Where the licence offers MIT and there is an MIT text, only that, notices and what AND also asks for. */
function choose(pkg, files) {
  const all = terms(pkg.license ?? '');
  if (!all.some((t) => t.length > 1 && t.includes('MIT')) || !files.some(isMit)) return files;
  const also = all.filter((t) => !(t.length > 1 && t.includes('MIT'))).map((t) => t[0].split('-')[0].toLowerCase()).filter((k) => k !== 'mit');
  const match = (k) => files.filter(([name]) => name.toLowerCase().includes(k));
  // A required licence without a file of its own may be inside any of them.
  if (also.some((k) => !match(k).length)) return files;
  const keep = new Set([...files.filter(isMit), ...match('notice'), ...also.flatMap(match)]);
  return files.filter((f) => keep.has(f));
}

/** For a package that ships no licence file: the standard text of what it declares. */
function standardText(pkg) {
  const choices = terms(pkg.license)[0];
  const id = choices.includes('MIT') ? 'MIT' : choices[0];
  const file = path.join(ROOT, 'tools/license-texts', `${id}.txt`);
  if (!fs.existsSync(file)) throw new Error(`${pkg.name} ${pkg.version} has no licence file: add tools/license-texts/${id}.txt`);
  const holder = pkg.authors.join(', ') || `the ${pkg.name} authors`;
  return clean(`Copyright (c) ${holder}\n\n${fs.readFileSync(file, 'utf8')}`);
}

function generate() {
  const npm = npmPackages();
  const rust = crates();
  const sections = [
    ['Fonts', npm.filter((p) => p.name.startsWith('@fontsource'))],
    ['npm packages', npm.filter((p) => !p.name.startsWith('@fontsource'))],
    ['Rust crates', rust],
  ];
  const blocks = new Map(); // text -> { section, packages }
  const add = (section, pkg, text) => {
    const block = blocks.get(text) ?? blocks.set(text, { section, packages: new Set() }).get(text);
    block.packages.add(pkg);
  };
  const missing = [];
  for (const [section, packages] of sections) {
    for (const pkg of packages) {
      const files = choose(pkg, licenseFiles(pkg));
      if (!files.length) {
        if (!pkg.license) throw new Error(`${pkg.name} ${pkg.version} has no licence expression and no licence file`);
        missing.push(`${pkg.name} ${pkg.version} (${pkg.license}; ${pkg.authors.join(', ') || 'no authors listed'})`);
        add(section, pkg, standardText(pkg));
      }
      for (const [, text] of files) add(section, pkg, text);
    }
  }
  const loaders = rust.filter((p) => p.name === 'webview2-com-sys').map((p) => p.version);
  if (loaders.join() !== WEBVIEW2_CRATE) {
    throw new Error(`webview2-com-sys is ${loaders.join(', ') || 'gone'}, the WebView2 texts were taken for ${WEBVIEW2_CRATE}: check tools/license-texts/WebView2-*.txt, WEBVIEW2_CRATE and WEBVIEW2_PACKAGE`);
  }
  const WEBVIEW2 = 'Microsoft Edge WebView2 loader (Windows)';
  const loader = { name: 'Microsoft.Web.WebView2', version: WEBVIEW2_PACKAGE, url: 'https://www.nuget.org/packages/Microsoft.Web.WebView2' };
  for (const file of ['WebView2-LICENSE.txt', 'WebView2-NOTICE.txt']) add(WEBVIEW2, loader, clean(fs.readFileSync(path.join(ROOT, 'tools/license-texts', file), 'utf8')));
  const std = { name: 'Rust standard library', version: '', license: 'MIT', url: 'https://github.com/rust-lang/rust', authors: ['The Rust Project Contributors'] };
  add('Rust standard library', std, standardText(std));

  const rule = '-'.repeat(40);
  let out = 'Third-party software and fonts in Matt Game Recorder\nGenerated by tools/licenses.mjs. Do not edit by hand.\n';
  for (const title of [...sections.map(([t]) => t), WEBVIEW2, 'Rust standard library']) {
    out += `\n${'='.repeat(40)}\n${title}\n${'='.repeat(40)}\n`;
    for (const [text, { section, packages }] of blocks) {
      if (section !== title) continue;
      out += `\n${rule}\n`;
      for (const p of packages) {
        out += `${[p.name, p.version].filter(Boolean).join(' ')} | ${p.license ?? 'see the text'} | ${p.url}\n`;
        if (/\bMPL-2\.0\b/.test(p.license)) out += `The source code of ${p.name} is available at the address above.\n`;
      }
      out += `${rule}\n\n${text}\n`;
    }
  }
  return { out, missing };
}

const { out, missing } = generate();
if (missing.length) console.log(`Packages without a licence file:\n  ${missing.join('\n  ')}`);
if (process.argv.includes('--check')) {
  if (!fs.existsSync(OUT) || fs.readFileSync(OUT, 'utf8') !== out) {
    console.error('licenses/THIRD-PARTY.txt is out of date: run `npm run licenses` and commit the file.');
    process.exit(1);
  }
  console.log('licenses/THIRD-PARTY.txt is up to date.');
} else {
  fs.writeFileSync(OUT, out);
  console.log(`Wrote licenses/THIRD-PARTY.txt (${out.length} characters).`);
}
