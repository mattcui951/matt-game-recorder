<script lang="ts">
  import { open as openDialog, save as saveDialog } from '@tauri-apps/plugin-dialog';
  import FontPicker from '../components/FontPicker.svelte';
  import Icon from '../components/Icon.svelte';
  import Segmented from '../components/Segmented.svelte';
  import Select from '../components/Select.svelte';
  import Slider from '../components/Slider.svelte';
  import Toggle from '../components/Toggle.svelte';
  import { api } from '../lib/api';
  import { app, errorText, osName, setAppearance, setZoom, toast } from '../lib/state.svelte';
  import {
    activeThemeId,
    allThemes,
    clampSize,
    customToTheme,
    DEFAULT_APPEARANCE,
    DEFAULT_FONT_UI,
    DEFAULT_LOOK,
    densityOf,
    detailOf,
    hasLook,
    OLD_LOOK,
    parseThemeFile,
    shownZoom,
    storedColors,
    systemDark,
    TEXT_COLORS,
    textColorOf,
    themeById,
    themeColors,
    themeFile,
  } from '../lib/appearance';
  import { isHex, THEMES, TOKENS, type ThemeDef, type TokenKey } from '../lib/themes';
  import { nextZoom } from '../lib/zoom';
  import { t } from '../lib/i18n.svelte';

  /** Names of themes this app named are translated; the rest are their makers' names. */
  const themeName = (th: ThemeDef) => (th.custom ? th.name : (t.appearance.themeNames[th.id] ?? th.name));
  const tokenLabel = (k: TokenKey) => t.appearance.tokens[k][0];
  const tokenHint = (k: TokenKey) => t.appearance.tokens[k][1];

  const a = $derived(app.settings!.appearance);
  const active = $derived(activeThemeId(a));
  const theme = $derived(themeById(a, active));
  const colors = $derived(themeColors(a, active));
  /** What the color rows edit; `colors` is what is drawn, which may be adjusted to stay readable. */
  const stored = $derived(storedColors(a, active));

  // ---------- text and layout ----------
  const choice = $derived(textColorOf(a));
  const custom = $derived(isHex(choice));
  const own = $derived(themeColors({ ...a, textColor: '' }, active).text);
  const picks = $derived([
    { id: '', label: t.appearance.fromTheme, color: own },
    ...(['soft', 'bright', 'warm'] as const).map((id) => ({ id, label: t.appearance[id], color: TEXT_COLORS[id][theme.dark ? 0 : 1] })),
  ]);
  let picker: HTMLInputElement;
  const pickCustom = () => {
    if (!custom) setAppearance((x) => (x.textColor = own));
  };
  function openPicker() {
    pickCustom();
    picker.showPicker();
  }
  const size = $derived(clampSize(a.textSize));
  const setSize = (v: number) => setAppearance((x) => (x.textSize = v));
  const zoom = $derived(shownZoom(a, app.settings!.ui.zoom));
  const isDefaultLook = $derived(hasLook(a, DEFAULT_LOOK) && app.settings!.ui.zoom === 100);
  function resetLook() {
    setZoom(100);
    setAppearance((x) => Object.assign(x, DEFAULT_LOOK));
  }
  const tweaks = $derived(theme.custom ? {} : (a.overrides[active] ?? {}));
  const tweakCount = $derived(Object.keys(tweaks).length);
  const builtIn = $derived(THEMES.find((x) => x.id === active));

  const groups = $derived([
    { id: 'dark', title: t.appearance.groupDark, list: THEMES.filter((x) => x.dark && !x.contrast) },
    { id: 'light', title: t.appearance.groupLight, list: THEMES.filter((x) => !x.dark && !x.contrast) },
    { id: 'contrast', title: t.appearance.groupContrast, list: THEMES.filter((x) => x.contrast) },
    { id: 'yours', title: t.appearance.groupYours, list: a.customThemes.map(customToTheme) },
  ]);

  function choose(th: ThemeDef) {
    setAppearance((x) => {
      if (!x.followSystem) x.theme = th.id;
      else if (th.dark) x.darkTheme = th.id;
      else x.lightTheme = th.id;
    });
  }
  const isChosen = (th: ThemeDef) => (a.followSystem ? th.id === a.darkTheme || th.id === a.lightTheme : th.id === a.theme);

  // ---------- colors ----------
  function setColor(key: TokenKey, raw: string) {
    const hex = (raw.startsWith('#') ? raw : `#${raw}`).trim().toLowerCase();
    if (!isHex(hex)) return;
    setAppearance((x) => {
      const custom = x.customThemes.find((c) => c.id === active);
      if (custom) {
        custom.colors[key] = hex;
        return;
      }
      const o = (x.overrides[active] ??= {});
      if (builtIn && builtIn.colors[key] === hex) delete o[key];
      else o[key] = hex;
      if (!Object.keys(o).length) delete x.overrides[active];
    });
  }
  function resetColor(key: TokenKey) {
    setAppearance((x) => {
      const o = x.overrides[active];
      if (!o) return;
      delete o[key];
      if (!Object.keys(o).length) delete x.overrides[active];
    });
  }
  function resetAll() {
    setAppearance((x) => {
      delete x.overrides[active];
    });
  }

  // ---------- your themes ----------
  let naming = $state<'new' | 'rename' | null>(null);
  let nameDraft = $state('');
  let confirmDelete = $state(false);

  function startNaming(kind: 'new' | 'rename') {
    naming = kind;
    nameDraft = kind === 'rename' ? theme.name : tweakCount || theme.custom ? t.appearance.mine(themeName(theme)) : t.appearance.my(themeName(theme));
  }
  function commitName() {
    const name = nameDraft.trim().slice(0, 40);
    if (!name) return;
    if (naming === 'rename') {
      setAppearance((x) => {
        const c = x.customThemes.find((ct) => ct.id === active);
        if (c) c.name = name;
      });
    } else {
      const id = `custom-${Date.now().toString(36)}`;
      const from = theme;
      setAppearance((x) => {
        x.customThemes.push({ id, name, dark: from.dark, colors: { ...stored } });
        // The tweaks now live in the new theme; the built-in goes back to its own colors.
        if (!from.custom) delete x.overrides[from.id];
        if (!x.followSystem) x.theme = id;
        else if (from.dark) x.darkTheme = id;
        else x.lightTheme = id;
      });
      toast(t.appearance.savedTheme(name), 'ok');
    }
    naming = null;
  }
  function deleteTheme() {
    const name = theme.name;
    setAppearance((x) => {
      x.customThemes = x.customThemes.filter((ct) => ct.id !== active);
      if (x.theme === active) x.theme = DEFAULT_APPEARANCE.theme;
      if (x.darkTheme === active) x.darkTheme = DEFAULT_APPEARANCE.darkTheme;
      if (x.lightTheme === active) x.lightTheme = DEFAULT_APPEARANCE.lightTheme;
    });
    confirmDelete = false;
    toast(t.appearance.deletedTheme(name), 'info');
  }

  async function exportTheme() {
    try {
      const name = theme.custom || !tweakCount ? themeName(theme) : t.appearance.mine(themeName(theme));
      const path = await saveDialog({ defaultPath: `${name.replace(/[\\/:*?"<>|]/g, '')}.json`, filters: [{ name: t.appearance.fileFilter, extensions: ['json'] }] });
      if (!path) return;
      await api.writeThemeFile(path, themeFile(name, theme.dark, stored));
      toast(t.appearance.exported(name), 'ok');
    } catch (e) {
      toast(errorText(e), 'error');
    }
  }
  async function importTheme() {
    try {
      const path = await openDialog({ multiple: false, filters: [{ name: t.appearance.fileFilter, extensions: ['json'] }] });
      if (typeof path !== 'string') return;
      const file = parseThemeFile(await api.readThemeFile(path));
      const id = `custom-${Date.now().toString(36)}`;
      setAppearance((x) => {
        x.customThemes.push({ id, name: file.name, dark: file.dark, colors: { ...file.colors } });
        if (!x.followSystem) x.theme = id;
        else if (file.dark) x.darkTheme = id;
        else x.lightTheme = id;
      });
      toast(t.appearance.imported(file.name), 'ok');
    } catch (e) {
      toast(e instanceof Error ? e.message : errorText(e), 'error');
    }
  }

  function restoreDefaults() {
    setZoom(100);
    setAppearance((x) => {
      const keep = x.customThemes;
      Object.assign(x, structuredClone(DEFAULT_APPEARANCE), { customThemes: keep });
    });
    toast(t.appearance.restored, 'info');
  }

  const lightOptions = $derived(allThemes(a).filter((x) => !x.dark).map((x) => ({ value: x.id, label: themeName(x) })));
  const darkOptions = $derived(allThemes(a).filter((x) => x.dark).map((x) => ({ value: x.id, label: themeName(x) })));
  const SAMPLE = [
    { k: 'you', icon: 'swords' },
    { k: 'death', icon: 'skull' },
    { k: 'assist', icon: 'assist' },
    { k: 'objective', icon: 'baron' },
    { k: 'win', icon: 'trophy' },
    { k: 'warn', icon: 'disk' },
    { k: 'mark', icon: 'flag' },
  ];
</script>

<div class="ap">
  <h1>{t.appearance.title}</h1>
  <p class="lead">{t.appearance.lead}</p>

  <section class="group" aria-labelledby="g-text">
    <div class="sec-head">
      <h2 id="g-text">{t.appearance.textSec}</h2>
      <span class="look">
        {#if !isDefaultLook}<button class="btn sm" onclick={resetLook}><Icon name="undo" size={14} />{t.appearance.reset}</button>{/if}
        <button class="btn sm" title={t.appearance.oldHint} disabled={hasLook(a, OLD_LOOK)} onclick={() => setAppearance((x) => Object.assign(x, OLD_LOOK))}>{t.appearance.old}</button>
      </span>
    </div>
    <div class="frame">
      <div class="sample" aria-hidden="true">
        <span class="s-pic"></span>
        <span class="s-text"><b>{t.appearance.sampleTitle}</b><span>{t.appearance.sampleSub}</span><small>{t.appearance.sampleHint}</small></span>
        <span class="s-win">{t.common.victory}</span>
        <span class="s-kda"><i class="k">12</i>/<i class="d">3</i>/<i class="as">9</i></span>
        <span class="btn primary sm">{t.appearance.primary}</span>
      </div>
      <div class="row">
        <span>{t.appearance.fontUi}<small>{t.appearance.fontUiHint}</small></span>
        <FontPicker label={t.appearance.fontUi} value={a.fontUi} fallback={DEFAULT_FONT_UI} onchange={(v) => setAppearance((x) => (x.fontUi = v))} />
      </div>
      <div class="row">
        <span>{t.appearance.fontScore}<small>{t.appearance.fontScoreHint}</small></span>
        <FontPicker label={t.appearance.fontScore} value={a.fontScore} fallback={a.fontUi || DEFAULT_FONT_UI} onchange={(v) => setAppearance((x) => (x.fontScore = v))} />
      </div>
      <div class="row">
        <span>{t.appearance.size}<small>{t.appearance.sizeHint}</small></span>
        <div class="ctl step">
          <button class="icon-btn" aria-label={t.appearance.textSmaller} disabled={size <= 80} onclick={() => setSize(size - 5)}><Icon name="minus" size={16} /></button>
          <Slider label={t.appearance.size} value={size} min={80} max={150} step={5} suffix="%" onchange={setSize} onRelease />
          <button class="icon-btn" aria-label={t.appearance.textLarger} disabled={size >= 150} onclick={() => setSize(size + 5)}><Icon name="plus" size={16} /></button>
        </div>
      </div>
      <div class="row">
        <span>{t.appearance.color}<small>{custom && choice.toLowerCase() !== colors.text ? t.appearance.adjusted(colors.text) : t.appearance.colorHint}</small></span>
        <div class="picks" role="radiogroup" aria-label={t.appearance.color}>
          {#each picks as pick (pick.id)}
            <label class="pick" class:on={choice === pick.id}>
              <input type="radio" name="text-color" checked={choice === pick.id} onchange={() => setAppearance((x) => (x.textColor = pick.id))} />
              <span class="aa" aria-hidden="true" style="color:{pick.color}">Aa</span>{pick.label}
            </label>
          {/each}
          <!-- A click (not an arrow key passing by) also opens the color window. -->
          <label class="pick" class:on={custom} onclickcapture={(e) => e.detail && openPicker()}>
            <input type="radio" name="text-color" checked={custom} onchange={pickCustom} onkeydown={(e) => e.key === 'Enter' && openPicker()} />
            <span class="aa" aria-hidden="true" style="color:{custom ? colors.text : own}">Aa</span>{t.appearance.custom}
          </label>
          <input bind:this={picker} class="picker" type="color" tabindex="-1" aria-hidden="true" value={custom ? choice : own} oninput={(e) => setAppearance((x) => (x.textColor = e.currentTarget.value))} />
        </div>
      </div>
    </div>
  </section>

  <section class="group" aria-labelledby="g-layout">
    <h2 id="g-layout">{t.appearance.layoutSec}</h2>
    <div class="frame">
      <div class="row">
        <span>{t.appearance.density}<small>{t.appearance.densityHint}</small></span>
        <div class="ctl">
          <Segmented
            label={t.appearance.density}
            value={densityOf(a)}
            onchange={(v) => setAppearance((x) => (x.density = v))}
            options={[
              { value: 'compact', label: t.appearance.compact },
              { value: 'standard', label: t.appearance.standard },
              { value: 'spacious', label: t.appearance.spacious },
            ]}
          />
        </div>
      </div>
      <div class="row">
        <span>{t.appearance.detail}<small>{t.appearance.detailHint}</small></span>
        <div class="ctl">
          <Segmented
            label={t.appearance.detail}
            value={detailOf(a)}
            onchange={(v) => setAppearance((x) => (x.detail = v))}
            options={[
              { value: 'simple', label: t.appearance.simple },
              { value: 'standard', label: t.appearance.standard },
              { value: 'full', label: t.appearance.full },
            ]}
          />
        </div>
      </div>
      <div class="row">
        <span>{t.appearance.corners}</span>
        <div class="ctl">
          <Segmented
            label={t.appearance.corners}
            value={a.corners}
            onchange={(v) => setAppearance((x) => (x.corners = v))}
            options={[
              { value: 'sharp', label: t.appearance.sharp },
              { value: 'default', label: t.appearance.default },
              { value: 'round', label: t.appearance.rounded },
            ]}
          />
        </div>
      </div>
      <div class="row">
        <span>{t.appearance.zoom}<small>{t.appearance.zoomHint}</small></span>
        <div class="ctl step">
          <button class="icon-btn" aria-label={t.session.zoomOut} disabled={nextZoom(zoom, 'out', 100) === zoom} onclick={() => setZoom(nextZoom(zoom, 'out', 100))}><Icon name="minus" size={16} /></button>
          <Slider label={t.appearance.zoom} value={zoom} min={50} max={200} step={10} suffix="%" onchange={setZoom} onRelease />
          <button class="icon-btn" aria-label={t.session.zoomIn} disabled={nextZoom(zoom, 'in', 100) === zoom} onclick={() => setZoom(nextZoom(zoom, 'in', 100))}><Icon name="plus" size={16} /></button>
        </div>
      </div>
    </div>
  </section>

  <section class="group" aria-labelledby="g-theme">
    <h2 id="g-theme">{t.appearance.theme}</h2>
    <div class="frame">
      <div class="row">
        <span>{t.appearance.follow(osName())}<small>{t.appearance.followHint(systemDark(), osName())}</small></span>
        <Toggle label={t.appearance.follow(osName())} checked={a.followSystem} onchange={(v) => setAppearance((x) => (x.followSystem = v))} />
      </div>
      {#if a.followSystem}
        <div class="row sub"><span>{t.appearance.lightTheme}</span><div class="ctl"><Select label={t.appearance.lightTheme} value={a.lightTheme} options={lightOptions} onchange={(v) => setAppearance((x) => (x.lightTheme = v))} /></div></div>
        <div class="row sub"><span>{t.appearance.darkTheme}</span><div class="ctl"><Select label={t.appearance.darkTheme} value={a.darkTheme} options={darkOptions} onchange={(v) => setAppearance((x) => (x.darkTheme = v))} /></div></div>
      {/if}

      {#each groups as g (g.id)}
        {#if g.list.length}
          <div>
            <h3>{g.title}</h3>
            <div class="themes">
              {#each g.list as th (th.id)}
                {@const c = themeColors(a, th.id)}
                <button
                  class="tc"
                  class:on={th.id === active}
                  class:chosen={isChosen(th)}
                  aria-pressed={th.id === active}
                  onclick={() => choose(th)}
                  style="--p-bg:{c.bg};--p-sunk:{c.bgSunk};--p-panel:{c.panel};--p-panel2:{c.panel2};--p-seam:{c.seam};--p-text:{c.text};--p-text3:{c.text3};--p-you:{c.you};--p-death:{c.death};--p-obj:{c.objective};--p-win:{c.win};--p-assist:{c.assist}"
                >
                  <span class="tc-prev" aria-hidden="true">
                    <span class="tc-top"><i></i><i></i><i></i></span>
                    <span class="tc-card">
                      <span class="tc-l1"></span>
                      <span class="tc-l2"></span>
                      <span class="tc-dots"><i style="background:var(--p-you)"></i><i style="background:var(--p-death)"></i><i style="background:var(--p-obj)"></i><i style="background:var(--p-win)"></i><i style="background:var(--p-assist)"></i></span>
                    </span>
                    <span class="tc-btn"></span>
                  </span>
                  <span class="tc-name">
                    <span>{themeName(th)}</span>
                    {#if a.followSystem && th.id === a.darkTheme}<span class="badge">{t.appearance.badgeDark}</span>{:else if a.followSystem && th.id === a.lightTheme}<span class="badge">{t.appearance.badgeLight}</span>{:else if th.id === active}<Icon name="check" size={14} />{/if}
                  </span>
                  {#if a.overrides[th.id]}<span class="tweaked">{t.appearance.tweaked}</span>{/if}
                </button>
              {/each}
            </div>
          </div>
        {/if}
      {/each}
      <div class="actions">
        <button class="btn sm" onclick={importTheme}><Icon name="open" size={14} />{t.appearance.importTheme}</button>
      </div>
    </div>
  </section>

  <section class="group" aria-labelledby="g-colors">
    <div class="sec-head">
      <h2 id="g-colors">{t.appearance.colorsOf(themeName(theme))}</h2>
      {#if tweakCount}<button class="btn ghost sm" onclick={resetAll}><Icon name="undo" size={14} />{t.appearance.resetChanges(tweakCount)}</button>{/if}
    </div>
    <p class="sub-lead">
      {theme.custom ? t.appearance.ownTheme : t.appearance.keptFor(themeName(theme))}
    </p>

    <div class="frame">
      <div class="preview" aria-label={t.appearance.preview}>
        <div class="pv-row">
          {#each SAMPLE as s (s.k)}
            <span class="chip" style="--c:var(--{s.k})"><Icon name={s.icon} size={13} />{t.appearance.sample[s.k]}</span>
          {/each}
        </div>
        <div class="pv-row">
          <button class="btn primary sm" tabindex="-1">{t.appearance.primary}</button>
          <button class="btn sm" tabindex="-1">{t.appearance.button}</button>
          <button class="btn danger sm" tabindex="-1">{t.common.delete}</button>
          <span class="pv-text"><span>{t.appearance.text}</span><span class="t2">{t.appearance.secondary}</span><span class="t3">{t.appearance.mutedHint}</span></span>
        </div>
      </div>
      <details class="adv">
        <summary><Icon name="chevron-right" size={14} />{t.appearance.changeColors}</summary>
        {#each ['Surfaces', 'Text', 'Accents'] as grp (grp)}
          <div>
          <h3>{t.appearance.groups[grp]}</h3>
          {#if grp === 'Text' && choice}
            <p class="sub-lead">{t.appearance.textReplaced}</p>
          {:else}
            <div class="tokens">
              {#each TOKENS.filter((tk) => tk.group === grp) as tk (tk.key)}
                {@const val = stored[tk.key]}
                <div class="tok">
                  <label class="swatch" style="background:{val}" title={t.appearance.pickColor(tokenLabel(tk.key))}>
                    <input type="color" value={val} aria-label={t.appearance.colorAria(tokenLabel(tk.key))} oninput={(e) => setColor(tk.key, (e.currentTarget as HTMLInputElement).value)} />
                  </label>
                  <span class="tok-name">
                    <span>{tokenLabel(tk.key)}{#if tk.key in tweaks}<span class="changed">{t.appearance.changed}</span>{/if}</span>
                    <small>{colors[tk.key] !== val ? t.appearance.adjusted(colors[tk.key]) : tokenHint(tk.key)}</small>
                  </span>
                  <input
                    class="field hex num"
                    value={val}
                    spellcheck="false"
                    maxlength="7"
                    aria-label={t.appearance.hexAria(tokenLabel(tk.key))}
                    onchange={(e) => {
                      const el = e.currentTarget as HTMLInputElement;
                      setColor(tk.key, el.value);
                      el.value = stored[tk.key];
                    }}
                  />
                  {#if tk.key in tweaks}
                    <button class="icon-btn" title={t.appearance.backTo(themeName(theme))} aria-label={t.appearance.resetToken(tokenLabel(tk.key))} onclick={() => resetColor(tk.key)}><Icon name="undo" size={15} /></button>
                  {:else}
                    <span class="icon-gap"></span>
                  {/if}
                </div>
              {/each}
            </div>
          {/if}
          </div>
        {/each}
      </details>
      <div class="actions">
        {#if naming}
          <input
            class="field name"
            bind:value={nameDraft}
            maxlength="40"
            aria-label={t.appearance.themeName}
            onkeydown={(e) => {
              if (e.key === 'Enter') commitName();
              if (e.key === 'Escape') naming = null;
            }}
          />
          <button class="btn primary sm" disabled={!nameDraft.trim()} onclick={commitName}>{naming === 'new' ? t.appearance.saveTheme : t.common.rename}</button>
          <button class="btn ghost sm" onclick={() => (naming = null)}>{t.common.cancel}</button>
        {:else if confirmDelete}
          <span class="dim">{t.appearance.deleteAsk(themeName(theme))}</span>
          <button class="btn danger sm" onclick={deleteTheme}>{t.appearance.deleteTheme}</button>
          <button class="btn ghost sm" onclick={() => (confirmDelete = false)}>{t.appearance.keepIt}</button>
        {:else}
          <button class="btn sm" onclick={() => startNaming('new')}><Icon name="plus" size={14} />{t.appearance.saveAsNew}</button>
          <button class="btn sm" onclick={exportTheme}><Icon name="export" size={14} />{t.appearance.export}</button>
          {#if theme.custom}
            <button class="btn ghost sm" onclick={() => startNaming('rename')}><Icon name="edit" size={14} />{t.common.rename}</button>
            <button class="btn danger sm" onclick={() => (confirmDelete = true)}><Icon name="trash" size={14} />{t.common.delete}</button>
          {/if}
        {/if}
      </div>
    </div>
  </section>

  <section class="group" aria-labelledby="g-restore">
    <div class="frame">
      <div class="row">
        <span><span id="g-restore">{t.appearance.restore}</span><small>{t.appearance.restoreHint}</small></span>
        <button class="btn sm" onclick={restoreDefaults}><Icon name="restore" size={14} />{t.appearance.restoreButton}</button>
      </div>
    </div>
  </section>
</div>

<style>
  .ap {
    max-width: 52em;
  }
  h3 {
    margin: 0 0 calc(8px * var(--sp));
    font-size: var(--fs-label);
    font-weight: 600;
    color: var(--text-2);
    letter-spacing: 0.02em;
  }
  .sec-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: calc(16px * var(--sp));
  }
  .ctl {
    width: min(24em, 100%);
    flex: none;
  }
  .look {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: calc(8px * var(--sp));
  }
  .step {
    display: flex;
    align-items: center;
    gap: calc(4px * var(--sp));
  }
  .step > :global(.slider) {
    flex: 1;
  }
  .picks {
    display: flex;
    flex-wrap: wrap;
    gap: calc(6px * var(--sp));
  }
  .pick {
    position: relative;
    display: grid;
    justify-items: center;
    gap: 2px;
    min-width: 4.8em;
    padding: calc(6px * var(--sp)) calc(8px * var(--sp));
    border-radius: var(--r-md);
    background: var(--panel);
    box-shadow: inset 0 0 0 1px var(--seam-strong);
    color: var(--text-2);
    font-size: var(--fs-label);
    cursor: pointer;
  }
  .pick:hover {
    background: var(--panel-2);
  }
  .pick.on {
    box-shadow: inset 0 0 0 2px var(--you);
    color: var(--text);
  }
  .pick:focus-within {
    outline: 2px solid var(--you);
    outline-offset: 2px;
  }
  .pick input {
    position: absolute;
    inset: 0;
    opacity: 0;
    cursor: pointer;
  }
  .aa {
    font-size: var(--fs-section);
    font-weight: 600;
    line-height: 1.3;
  }
  /* Only there to open the color window. */
  .picker {
    width: 0;
    height: 0;
    padding: 0;
    border: 0;
    opacity: 0;
  }
  .sample {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: calc(8px * var(--sp)) calc(18px * var(--sp));
  }
  .s-pic {
    width: calc(44px * var(--hk));
    aspect-ratio: 1;
    border-radius: var(--r-md);
    background: linear-gradient(140deg, var(--assist), var(--you));
    opacity: 0.7;
  }
  .s-text {
    display: grid;
    flex: 1 1 14em;
    min-width: 0;
  }
  .s-text b {
    font-family: var(--font-title);
    font-size: var(--fs-title);
    font-weight: 600;
  }
  .s-text span {
    color: var(--text-2);
    font-size: var(--fs-label);
  }
  .s-text small {
    color: var(--text-3);
    font-size: var(--fs-note);
  }
  .s-win {
    color: var(--win);
    font-weight: 700;
    font-size: var(--fs-label);
  }
  .s-kda {
    font-family: var(--font-display);
    font-size: var(--fs-score);
    font-weight: 600;
    color: var(--text-3);
  }
  .s-kda i {
    font-style: normal;
  }
  .k {
    color: var(--you);
  }
  .d {
    color: var(--death);
  }
  .as {
    color: var(--assist);
  }
  .dim {
    color: var(--text-3);
    font-size: var(--fs-label);
  }

  /* Theme cards: a tiny mock of the app in that theme. */
  .themes {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(11.5em, 1fr));
    gap: calc(10px * var(--sp));
  }
  .tc {
    position: relative;
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    min-width: 0;
    gap: calc(8px * var(--sp));
    padding: calc(6px * var(--sp)) calc(6px * var(--sp)) calc(8px * var(--sp));
    border-radius: var(--r-lg);
    background: var(--panel-2);
    box-shadow: inset 0 0 0 1px var(--seam);
    text-align: left;
    color: var(--text);
    transition: box-shadow 140ms var(--ease-out);
  }
  .tc-name > span:first-child {
    min-width: 0;
  }
  .tc:hover {
    box-shadow: inset 0 0 0 1px var(--seam-strong);
  }
  .tc.chosen {
    box-shadow: inset 0 0 0 2px var(--you);
  }
  .tc-prev {
    display: grid;
    grid-template-rows: 12px 1fr;
    height: 74px;
    border-radius: calc(var(--r-lg) - 2px);
    background: var(--p-bg);
    box-shadow: inset 0 0 0 1px var(--p-seam);
    overflow: hidden;
    position: relative;
  }
  .tc-top {
    display: flex;
    gap: calc(3px * var(--sp));
    align-items: center;
    padding: 0 calc(6px * var(--sp));
    background: var(--p-sunk);
  }
  .tc-top i {
    width: 14px;
    height: 3px;
    border-radius: 2px;
    background: var(--p-text3);
    opacity: 0.6;
  }
  .tc-card {
    margin: calc(7px * var(--sp)) calc(8px * var(--sp)) 0;
    padding: calc(6px * var(--sp)) calc(7px * var(--sp));
    display: grid;
    gap: calc(4px * var(--sp));
    align-content: start;
    background: var(--p-panel);
    border-radius: 3px;
    box-shadow: inset 0 0 0 1px var(--p-seam);
    width: 70%;
  }
  .tc-l1 {
    height: 5px;
    width: 70%;
    border-radius: 2px;
    background: var(--p-text);
  }
  .tc-l2 {
    height: 4px;
    width: 46%;
    border-radius: 2px;
    background: var(--p-text3);
  }
  .tc-dots {
    display: flex;
    gap: calc(3px * var(--sp));
    margin-top: 2px;
  }
  .tc-dots i {
    width: 7px;
    height: 7px;
    border-radius: 50%;
  }
  .tc-btn {
    position: absolute;
    right: 8px;
    bottom: 8px;
    width: 26px;
    height: 10px;
    border-radius: 3px;
    background: var(--p-you);
  }
  .tc-name {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: calc(6px * var(--sp));
    padding: 0 calc(4px * var(--sp));
    font-size: var(--fs-label);
    font-weight: 600;
    min-height: 18px;
  }
  .tc-name > span:first-child {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .tc-name :global(svg) {
    color: var(--you);
    flex: none;
  }
  .badge {
    flex: none;
    font-size: var(--fs-tag);
    font-weight: 600;
    padding: 1px calc(5px * var(--sp));
    border-radius: var(--r-sm);
    background: var(--you);
    color: var(--you-ink);
  }
  .tweaked {
    position: absolute;
    top: 10px;
    right: 10px;
    font-size: var(--fs-tag);
    padding: 0 calc(5px * var(--sp));
    border-radius: var(--r-sm);
    background: var(--scrim);
    color: var(--text-2);
  }

  /* Live preview of the accent and text colors. */
  .preview {
    display: grid;
    gap: calc(10px * var(--sp));
  }
  .pv-row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: calc(6px * var(--sp));
  }
  .chip {
    display: inline-flex;
    align-items: center;
    gap: calc(5px * var(--sp));
    height: calc(24px * var(--hk));
    padding: 0 calc(8px * var(--sp));
    border-radius: var(--r-sm);
    background: color-mix(in oklab, var(--c) 14%, transparent);
    color: var(--c);
    font-size: var(--fs-note);
    font-weight: 600;
  }
  .pv-text {
    display: flex;
    gap: calc(12px * var(--sp));
    margin-left: calc(8px * var(--sp));
    font-size: var(--fs-label);
  }
  .t2 {
    color: var(--text-2);
  }
  .t3 {
    color: var(--text-3);
  }

  /* Color rows are rows of the frame: their lines run its whole width. */
  .tokens {
    display: grid;
    margin-inline: calc(-1 * max(12px, 16px * var(--sp)));
  }
  .tok {
    display: grid;
    grid-template-columns: calc(30px * var(--wk)) 1fr calc(96px * var(--wk)) calc(30px * var(--wk));
    align-items: center;
    gap: calc(12px * var(--sp));
    padding: calc(7px * var(--sp)) max(12px, calc(16px * var(--sp)));
  }
  .tok + .tok {
    border-top: 1px solid var(--seam);
  }
  .swatch {
    position: relative;
    width: 30px;
    height: 30px;
    border-radius: var(--r-md);
    box-shadow: inset 0 0 0 1px color-mix(in oklab, var(--text) 25%, transparent);
    cursor: pointer;
  }
  .swatch input {
    position: absolute;
    inset: 0;
    opacity: 0;
    width: 100%;
    height: 100%;
    cursor: pointer;
  }
  .swatch:focus-within {
    outline: 2px solid var(--you);
    outline-offset: 2px;
  }
  .tok-name {
    display: grid;
    gap: 1px;
    min-width: 0;
    font-size: var(--fs-label);
  }
  .tok-name small {
    color: var(--text-3);
    font-size: var(--fs-note);
  }
  .changed {
    margin-left: calc(8px * var(--sp));
    padding: 0 calc(5px * var(--sp));
    border-radius: var(--r-sm);
    background: var(--panel-2);
    color: var(--text-2);
    font-size: var(--fs-tag);
  }
  .hex {
    width: min(calc(96px * var(--wk)), 100%);
    text-transform: lowercase;
  }
  .icon-gap {
    width: 30px;
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: calc(8px * var(--sp));
    min-height: calc(44px * var(--hk));
  }
  .field.name {
    width: min(calc(240px * var(--wk)), 100%);
  }
</style>
