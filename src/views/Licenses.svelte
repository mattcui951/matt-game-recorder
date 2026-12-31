<script lang="ts">
  import { openUrl } from '@tauri-apps/plugin-opener';
  import Icon from '../components/Icon.svelte';
  import { t } from '../lib/i18n.svelte';

  const SOURCE = 'https://github.com/mattcui951/matt-game-recorder';
  // Riot asks for these words; they stay English in every language.
  const RIOT = 'Matt Game Recorder was created under Riot Games\' "Legal Jibber Jabber" policy using assets owned by Riot Games. Riot Games does not endorse or sponsor this project.';

  // The files the installer ships, read only when an entry is opened.
  const file = (f: Promise<{ default: string }>) => f.then((m) => m.default);
  const ENTRIES = $derived([
    { title: 'Matt Game Recorder - MIT License', load: () => file(import('../../LICENSE?raw')) },
    {
      title: 'FFmpeg - GNU GPL version 3',
      load: () => Promise.all([file(import('../../licenses/FFmpeg.txt?raw')), file(import('../../licenses/GPL-3.0.txt?raw'))]).then((x) => x.join('\n\n')),
    },
    { title: t.settings.licenses.others, load: () => file(import('../../licenses/THIRD-PARTY.txt?raw')) },
  ]);
  let texts = $state<string[]>([]);

  async function opened(e: Event & { currentTarget: HTMLDetailsElement }, i: number) {
    if (e.currentTarget.open) texts[i] ??= await ENTRIES[i].load();
  }
</script>

<h1>{t.settings.nav.licenses}</h1>
<p class="lead">{t.settings.licenses.lead}</p>
<section class="group" aria-labelledby="g-own">
  <h2 id="g-own">Matt Game Recorder</h2>
  <div class="frame">
    <div class="row"><span>{t.settings.licenses.free}</span><button class="btn sm" onclick={() => openUrl(SOURCE)}><Icon name="open" size={15} />{t.settings.licenses.source}</button></div>
    <p class="riot" lang="en">{RIOT}</p>
  </div>
</section>
<section class="group" aria-labelledby="g-texts">
  <h2 id="g-texts">{t.settings.licenses.texts}</h2>
  <div class="frame">
    {#each ENTRIES as entry, i (i)}
      <details ontoggle={(e) => opened(e, i)}>
        <summary><Icon name="chevron-right" size={14} />{entry.title}</summary>
        <!-- A scrolling box has to take focus, or the keyboard cannot scroll it. -->
        <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
        <pre lang="en" tabindex="0" aria-label={entry.title}>{texts[i] ?? t.common.loading}</pre>
      </details>
    {/each}
  </div>
</section>

<style>
  .riot {
    color: var(--text-3);
    font-size: var(--fs-note);
  }
  pre {
    max-height: 50vh;
    overflow: auto;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    user-select: text;
    font-family: inherit;
    font-size: var(--fs-note);
  }
</style>
