// Both functions run inside the page (page.evaluate), so they use nothing from this module.

/** Controls off screen, clipped or covered; text cut without an ellipsis, spilling or overlapping. */
export const probe = () => {
  const bad = [];
  const css = getComputedStyle;
  const shown = (e) => css(e).visibility !== 'hidden' && css(e).display !== 'none' && css(e).pointerEvents !== 'none' && e.checkVisibility();
  const classes = (e) => String(e.className?.baseVal ?? e.className ?? '').split(' ').filter((c) => c && !c.startsWith('svelte')).join('.') || e.tagName;
  const name = (e) => classes(e) + ':' + (e.getAttribute('aria-label') || e.textContent || '').trim().slice(0, 14);
  const scroller = (e, axis) => {
    for (let p = e.parentElement; p; p = p.parentElement) if (/auto|scroll/.test(css(p)[axis === 'x' ? 'overflowX' : 'overflowY'])) return p;
    return null;
  };
  const popup = document.querySelector('.pop');
  const scope = popup || document.querySelector('.shell, .dash');

  for (const e of scope.querySelectorAll('button, input, select, a, summary, [role=button]')) {
    if (!shown(e)) continue;
    const r = e.getBoundingClientRect();
    // The timelines place their marks by time, inside their own scrolling strip.
    if (r.width < 1 || e.closest('.tl .inner') || (e.closest('.track') && e.closest('.lanes'))) continue;
    if (e.type === 'color' || css(e).opacity === '0') continue;
    const x = r.left + r.width / 2;
    const y = r.top + r.height / 2;
    if ((r.left < -1 || r.right > innerWidth + 1) && !scroller(e, 'x')) bad.push('off-x ' + name(e));
    if ((r.top < -1 || r.bottom > innerHeight + 1) && !scroller(e, 'y')) bad.push('off-y ' + name(e));
    for (let p = e.parentElement; p; p = p.parentElement) {
      const s = css(p);
      if (/hidden|clip/.test(s.overflowX + s.overflowY)) {
        const q = p.getBoundingClientRect();
        if (r.right > q.right + 2 || r.left < q.left - 2 || r.bottom > q.bottom + 2 || r.top < q.top - 2) {
          if (!scroller(e, 'y') || !p.contains(scroller(e, 'y'))) bad.push('clipped ' + name(e) + ' by ' + classes(p));
        }
      }
      if (/auto|scroll/.test(s.overflowX + s.overflowY)) break;
    }
    if (x > 0 && x < innerWidth && y > 0 && y < innerHeight) {
      const top = document.elementFromPoint(x, y);
      const area = scroller(e, 'y')?.getBoundingClientRect();
      const inView = !area || (y > area.top + 3 && y < area.bottom - 3);
      const label = e.labels && [...e.labels].some((l) => l.contains(top));
      if (inView && top && !e.contains(top) && !top.contains(e) && !label && !top.closest('.selbar')) bad.push('covered ' + name(e) + ' by ' + name(top));
    }
  }

  const runs = [];
  const walker = document.createTreeWalker(scope, NodeFilter.SHOW_TEXT);
  for (let node; (node = walker.nextNode()); ) {
    if (!node.textContent.trim()) continue;
    const el = node.parentElement;
    if (!shown(el) && !el.closest('.zoom, .hover')) continue;
    if (el.closest('option, svg, .tl .inner, .lanes, .now-chip, .stamp') || +css(el).opacity < 0.05) continue;
    const range = document.createRange();
    range.selectNodeContents(node);
    const r = range.getBoundingClientRect();
    if (r.width < 1) continue;
    let cut = null;
    for (let p = el; p && p !== scope; p = p.parentElement) {
      const s = css(p);
      if (/hidden|clip/.test(s.overflowX)) {
        cut = p;
        break;
      }
      if (/auto|scroll/.test(s.overflowX + s.overflowY)) break;
    }
    if (cut) {
      const q = cut.getBoundingClientRect();
      const ellipsis = css(cut).textOverflow === 'ellipsis' || css(el).textOverflow === 'ellipsis';
      if (r.right > q.right + 2 && !ellipsis) bad.push('text-cut ' + name(el) + ' in ' + classes(cut));
      if (r.bottom > q.bottom + 3) bad.push('text-cut-y ' + name(el));
    }
    const button = el.closest('button, .tag, .btn');
    if (button && !cut) {
      const q = button.getBoundingClientRect();
      if (r.right > q.right + 1 || r.left < q.left - 1 || r.bottom > q.bottom + 2 || r.top < q.top - 2) bad.push('spills ' + name(button));
    }
    const clip = cut ? cut.getBoundingClientRect() : r;
    runs.push({ l: Math.max(r.left, clip.left), r: Math.min(r.right, clip.right), t: r.top, b: r.bottom, e: el, area: /auto|scroll/.test(css(el).overflowY) ? el : scroller(el, 'y'), lines: [...range.getClientRects()] });
  }
  // Positioned text (badges, pinned bars) lies over other text on purpose.
  const lifted = (e) => {
    for (let p = e; p && p !== scope; p = p.parentElement) if (/absolute|fixed|sticky/.test(css(p).position)) return true;
    return false;
  };
  for (const run of runs) run.lifted = lifted(run.e);
  for (let i = 0; i < runs.length; i++) {
    for (let j = i + 1; j < Math.min(runs.length, i + 40); j++) {
      const a = runs[i];
      const b = runs[j];
      if (a.area !== b.area || a.lifted || b.lifted || a.e === b.e) continue;
      if (Math.min(a.r, b.r) - Math.max(a.l, b.l) <= 2 || Math.min(a.b, b.b) - Math.max(a.t, b.t) <= 5) continue;
      const touch = a.lines.some((m) => b.lines.some((o) => Math.min(m.right, o.right) - Math.max(m.left, o.left) > 2 && Math.min(m.bottom, o.bottom) - Math.max(m.top, o.top) > 5));
      if (touch) bad.push('overlap ' + name(a.e) + ' + ' + name(b.e));
    }
  }
  if (document.documentElement.scrollWidth > innerWidth + 1) bad.push('page wider than window');
  return [...new Set(bad)];
};

/**
 * Match view: are the player controls, the event filters (or the trim and select bar), the tool
 * buttons and the whole timeline visible without scrolling, in the window and every clipping parent?
 */
export const hidden = () => {
  const bad = [];
  let over = 0;
  for (const e of document.querySelectorAll('.svi, .sv, .main, .stage')) if (e.scrollTop) bad.push('scrolled');
  const all = (s) => [...document.querySelectorAll(s)];
  const parts = { controls: all('.player .controls'), tools: all('.toolbar .tools'), filters: all('.toolbar .fchip, .trim-bar > *'), timeline: all('.tl') };
  for (const [part, els] of Object.entries(parts)) {
    if (!els.length) {
      bad.push('no ' + part);
      continue;
    }
    let out = 0;
    for (const e of els) {
      const r = e.getBoundingClientRect();
      let top = 0;
      let bottom = innerHeight;
      let left = 0;
      let right = innerWidth;
      for (let p = e.parentElement; p; p = p.parentElement) {
        if (!/auto|scroll|hidden|clip/.test(getComputedStyle(p).overflowY)) continue;
        const c = p.getBoundingClientRect();
        top = Math.max(top, c.top);
        bottom = Math.min(bottom, c.bottom);
        left = Math.max(left, c.left);
        right = Math.min(right, c.right);
      }
      out = Math.max(out, r.bottom - bottom, top - r.top, r.right - right, left - r.left);
    }
    if (out > 1) {
      bad.push('hidden ' + part);
      over = Math.max(over, Math.round(out));
    }
  }
  const box = document.querySelector('.video')?.getBoundingClientRect();
  if (box && box.height < 199.5) bad.push('video box ' + Math.round(box.height));
  return { bad, over, picture: Math.round(document.querySelector('.player video')?.getBoundingClientRect().height ?? 0) };
};
