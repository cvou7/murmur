<script lang="ts">
  // The lyrics module's one setting: look library songs up in the
  // background, slowly, so lyric search can find them. Shown only with the
  // module on. Played songs are looked up either way.
  import Said from "./Said.svelte";
  import { onMount } from "svelte";
  import Switch from "./Switch.svelte";
  import Loading from "./Loading.svelte";
  import { ApiError } from "../lib/api";
  import RowMenu from "./RowMenu.svelte";
  import ConfirmDialog from "./ConfirmDialog.svelte";
  import { useLyrics, megabytes, type Language, type LyricsLibrary, type LyricsSettings, type TranslationModel, type AutoFiles } from "../lib/lyrics.svelte";

  const lyrics = useLyrics();
  let settings = $state<LyricsSettings | null>(null);
  let progress = $state<LyricsLibrary | null>(null);
  /** What lyrics can be translated into, English first. */
  let languages = $state<Language[]>([]);
  let menu = $state<{ x: number; y: number } | null>(null);
  const into = $derived(languages.find((l) => l.code === settings?.translate_into));
  const named = (l: Language) => (l.native === l.name ? l.name : `${l.name} (${l.native})`);
  function pickLanguage(e: MouseEvent) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    menu = { x: r.left, y: r.bottom };
  }
  let error = $state<string | null>(null);
  let timer: ReturnType<typeof setTimeout> | undefined;

  async function load() {
    if (!lyrics) return;
    try {
      const r = await lyrics.settings();
      settings = r.settings;
      progress = r.library;
      languages = r.languages ?? [];
      error = null;
    } catch (e) {
      error = e instanceof ApiError ? e.message : String(e);
    }
    // Progress moves while the lookup runs.
    clearTimeout(timer);
    if (settings?.background && (progress?.waiting ?? 0) > 0) timer = setTimeout(load, 5000);
  }

  /** Translation models that are on this PC, to remove. */
  let models = $state<TranslationModel[]>([]);
  async function loadModels() {
    models = ((await lyrics?.models().catch(() => [])) ?? []).filter((m) => m.installed);
  }
  /** What auto-timing downloaded, to remove. */
  let auto = $state<AutoFiles | null>(null);
  async function loadAuto() {
    auto = (await lyrics?.autoFiles().catch(() => null)) ?? null;
  }
  async function removeAuto() {
    try {
      await lyrics?.autoRemove();
    } catch (e) {
      error = e instanceof ApiError ? e.message : String(e);
    }
    await loadAuto();
  }
  async function removeModel(id: string) {
    try {
      await lyrics?.removeModel(id);
      lyrics?.showHelps();
    } catch (e) {
      error = e instanceof ApiError ? e.message : String(e);
    }
    await loadModels();
  }

  const found = $derived(lyrics?.finding ?? null);
  const running = $derived((found?.waiting ?? 0) > 0);
  /** Asking before every song's file lyrics are dropped. */
  let dropping = $state(false);
  const n = (x: number) => x.toLocaleString();
  async function act(what: () => Promise<void> | undefined) {
    try {
      await what();
      error = null;
    } catch (e) {
      error = e instanceof ApiError ? e.message : String(e);
    }
  }

  async function set(change: Partial<LyricsSettings>) {
    if (!lyrics || !settings) return;
    const on = change.background ?? settings.background;
    try {
      const r = await lyrics.setSettings({ ...settings, ...change });
      settings = r.settings;
      progress = r.library;
      error = null;
      if (change.romanize !== undefined || change.translate !== undefined || change.translate_into !== undefined) lyrics.showHelps();
      clearTimeout(timer);
      if (on) timer = setTimeout(load, 3000);
    } catch (e) {
      error = e instanceof ApiError ? e.message : String(e);
    }
  }

  onMount(() => {
    void load();
    void loadModels();
    void loadAuto();
    void lyrics?.followFind();
    return () => clearTimeout(timer);
  });
</script>

{#if lyrics}
  <section aria-labelledby="lyrics-heading">
    <h3 id="lyrics-heading" class="twin">Lyrics</h3>
    <p class="hint">
      Lyrics come from your files first, then YouTube Music, LRCLIB and NetEase Cloud Music. Only sure matches are shown.
    </p>
    {#if settings}
      <div class="toggle-row">
        <Switch checked={settings.romanize} onchange={(on) => void set({ romanize: on })}>
          <span class="label">Latin letters under lyrics</span>
          <span class="detail">
            Romaji for Japanese, and the same for Russian, Korean and Chinese. Worked out on this computer.
          </span>
        </Switch>
      </div>
      <div class="toggle-row">
        <Switch checked={settings.translate} onchange={(on) => void set({ translate: on })}>
          <span class="label">Translation under lyrics</span>
          <span class="detail">
            A translation in the lyrics comes first, else a machine translation made on this computer. Each language asks before
            its one-time download.
          </span>
        </Switch>
      </div>
      {#if settings.translate && into}
        <div class="setting">
          <span class="label">Translate into</span>
          <span class="detail">
            Songs already in this language, or whose language isn't clear, show none.
            {into.code === "en" ? "" : "From any language but English it's translated twice, so expect it to be rougher."}
          </span>
          <button class="pick" aria-haspopup="menu" aria-label={`Translate into: ${into.name}`} onclick={pickLanguage}>
            <span>{named(into)}</span>
            <span class="chev" aria-hidden="true">⌄</span>
          </button>
        </div>
      {/if}
      <div class="toggle-row">
        <Switch checked={settings.karaoke} onchange={(on) => void set({ karaoke: on })}>
          <span class="label">Word-by-word lyrics</span>
          <span class="detail">
            Each word lights up as it's sung, where word timing is available.
          </span>
        </Switch>
      </div>
      <div class="setting">
        <span class="label">Find new lyrics</span>
        <span class="detail">
          Searches again for every library song with no lyrics or lyrics that aren't synced, the ones from your files too. Lyrics you
          wrote or picked stay, and no music file is changed. A few thousand songs take some hours, while Murmur is open.
        </span>
        {#if found?.total}
          <span class="detail" role="status">
            {n(found.total - found.waiting)} of {n(found.total)} songs done: {n(found.synced)} now synced{found.plain
              ? `, ${n(found.plain)} got unsynced lyrics`
              : ""}, {n(found.same)} with nothing better{found.none ? ` (${n(found.none)} now have no lyrics)` : ""}, {n(found.kept)} left as they were{found.failed
              ? `, ${n(found.failed)} couldn't be checked`
              : ""}.
            {found.offline ? "The lyrics sites aren't answering; it will try again." : ""}
          </span>
        {/if}
        <span class="actions">
          {#if running}
            <button class="action" onclick={() => void act(() => lyrics.stopFind())}>Stop</button>
          {:else}
            <button class="action" onclick={() => void act(() => lyrics.findNew(null))}>Search my library</button>
          {/if}
          {#if found?.undo}
            <button class="action" onclick={() => void act(() => lyrics.undoFind())}>Undo</button>
          {/if}
        </span>
      </div>
      <div class="setting">
        <span class="label">Lyrics saved in your files</span>
        <span class="detail">
          Drop them all and search online instead. Your files aren't changed, and lyrics you wrote stay. A song the lyrics sites don't
          have is left with none.
          {#if found?.files_off}Not used now for {n(found.files_off)} {found.files_off === 1 ? "song" : "songs"}.{/if}
        </span>
        <span class="actions">
          <button class="action" onclick={() => (dropping = true)}>Stop using them</button>
          {#if found?.files_off}
            <button class="action" onclick={() => void act(() => lyrics.useFileLyrics())}>Use them again</button>
          {/if}
        </span>
      </div>
      <details class="advanced">
        <summary>Advanced</summary>
      <div class="toggle-row">
        <Switch checked={settings.background} onchange={(on) => void set({ background: on })}>
          <span class="label">Find lyrics for library songs in the background</span>
          <span class="detail">
            Looks songs up slowly, one at a time, so lyric search can find them.
            {#if progress}
              {progress.with_lyrics.toLocaleString()} of {progress.songs.toLocaleString()} songs have lyrics{#if settings.background && progress.waiting > 0}; {progress.waiting.toLocaleString()} still to look up{/if}.
            {/if}
          </span>
        </Switch>
      </div>
      {#each models as m (m.id)}
        <div class="model">
          <span>{m.name} translation, {megabytes(m.size)}</span>
          <button onclick={() => void removeModel(m.id)}>Remove</button>
        </div>
      {/each}
      {#if auto?.installed}
        <div class="model">
          <span>Automatic lyric timing (voice model from Ultimate Vocal Remover, Meta's Omnilingual ASR), {megabytes(auto.size)}</span>
          <button onclick={() => void removeAuto()}>Remove</button>
        </div>
      {/if}
      </details>
    {:else if !error}
      <Loading label="Loading lyrics settings" />
    {/if}
    {#if error}<p class="error" role="alert"><Said text={error} /></p>{/if}
  </section>
{/if}

{#if dropping}
  <ConfirmDialog
    title="Stop using the lyrics in your files?"
    note="Every library song's file lyrics are dropped from Murmur and the lyrics sites are searched instead. Songs they don't have will have no lyrics. Your files aren't changed, and you can undo this."
    confirm="Stop using them"
    onAnswer={(yes) => {
      dropping = false;
      if (yes) void act(() => lyrics?.dropFileLyrics(null));
    }}
  />
{/if}

{#if menu}
  <RowMenu
    x={menu.x}
    y={menu.y}
    items={languages.map((l) => ({
      label: named(l),
      checked: l.code === into?.code,
      run: () => void set({ translate_into: l.code }),
    }))}
    onClose={() => (menu = null)}
  />
{/if}

<style>
  .actions {
    display: flex;
    gap: var(--space-2);
    margin-top: var(--space-2);
  }
  .model button,
  .action {
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-pill);
    background: transparent;
    padding: var(--space-1) var(--space-3);
    color: var(--color-text);
  }
  .model {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
  }
  .model + .model {
    margin-top: var(--space-2);
  }
</style>
