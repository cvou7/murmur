<script lang="ts">
  // The React module's settings: one switch, how strong, and
  // whether a gamepad rumbles. Shown only with the module on.
  import Said from "./Said.svelte";
  import RowMenu, { type MenuEntry } from "./RowMenu.svelte";
  import Slider from "./Slider.svelte";
  import Switch from "./Switch.svelte";
  import { ApiError } from "../lib/api";
  import { punches, STRENGTHS, useReact } from "../lib/react.svelte";

  let {
    others,
    onOthers,
  }: {
    /** The voice and highs move the glow and flash too. View state, kept by the screen. */
    others: boolean;
    onOthers: (on: boolean) => void;
  } = $props();

  const react = useReact();
  /** Each effect has its own switch, so the mix is the user's. */
  const LAYERS = [
    { key: "move_cover", field: "moveCover", label: "Cover", detail: "The cover grows a little with the bass." },
    { key: "glow", field: "glow", label: "Glow", detail: "A soft light in the cover's color rises from the player bar, and the waveform brightens." },
    { key: "lyrics", field: "lyrics", label: "Lyrics", detail: "In full screen, the line being sung swells a little with the bass." },
    { key: "backdrop", field: "backdrop", label: "Full-screen backdrop", detail: "The blurred art in full screen lifts with the bass." },
    { key: "volume", field: "volume", label: "Follow the volume", detail: "Softer at low volume, and still when muted." },
    { key: "punch", field: "punch", label: "Shake and blur", detail: "In full screen, the view jolts and the cover blurs on the hardest kicks." },
    { key: "punch_all", field: "punchAll", label: "Shake and blur everywhere", detail: "Shake and blur in the normal view and side panel too." },
    { key: "edge", field: "edge", label: "Edge light", detail: "The window's edges light up with hats and vocals." },
  ] as const;
  let error = $state<string | null>(null);
  let menu = $state<{ x: number; y: number } | null>(null);

  async function save(change: Parameters<NonNullable<typeof react>["set"]>[0]) {
    try {
      await react?.set(change);
      error = null;
    } catch (e) {
      error = e instanceof ApiError ? e.message : String(e);
    }
  }

  const items = $derived<MenuEntry[]>(
    STRENGTHS.map((s) => ({ label: s.label, checked: react?.strength === s.value, run: () => void save({ strength: s.value }) })),
  );
  const current = $derived(STRENGTHS.find((s) => s.value === react?.strength));

  function open(e: MouseEvent) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    menu = { x: r.left, y: r.bottom };
  }
</script>

{#if react}
  <section aria-labelledby="react-heading">
    <h3 id="react-heading" class="twin">React to music</h3>
    <p class="hint">
      The cover, glow and waveform move with the drums and drops while a song plays.
    </p>
    <div class="toggle-row">
      <Switch checked={react.enabled} onchange={(on) => void save({ enabled: on })}>
        <span class="label">React to the music</span>
        <span class="detail">Also off when your system is set to reduce motion.</span>
      </Switch>
    </div>
    {#if react.enabled}
      <div class="setting">
        <span class="label">How strong</span>
        <span class="detail">{current?.detail}</span>
        <button class="pick" aria-haspopup="menu" aria-label={`How strong: ${current?.label}`} onclick={open}>
          <span>{current?.label}</span>
          <span class="chev" aria-hidden="true">⌄</span>
        </button>
      </div>
      <details class="advanced">
        <summary>Effects <span class="detail">{LAYERS.filter((l) => react[l.field]).length + (others ? 1 : 0)} of {LAYERS.length + 1} on</span></summary>
      {#each LAYERS as l (l.key)}
        {@const locked = (l.key === "punch" || l.key === "punch_all") && !punches(react.chosen)}
        <fieldset class="toggle-row" disabled={locked}>
          <Switch checked={react[l.field]} onchange={(on) => void save({ [l.key]: on })}>
            <span class="label">{l.label}</span>
            <span class="detail">{l.detail}</span>
          </Switch>
        </fieldset>
      {/each}
      <div class="toggle-row">
        <Switch checked={others} onchange={onOthers}>
          <span class="label">Voice and highs too</span>
          <span class="detail">The glow, waveform flash and backdrop also move with singing and hats, so parts without bass stay alive. The cover and shake follow the bass.</span>
        </Switch>
      </div>
      </details>
      <details class="advanced">
        <summary>Advanced</summary>
      <div class="setting">
        <label class="label" for="react-sync">Sync</label>
        <span class="detail">
          Nudge this if the movement comes before or after the sound.
          {react.offsetMs === 0 ? "On time." : react.offsetMs > 0 ? `${react.offsetMs} ms later.` : `${-react.offsetMs} ms earlier.`}
        </span>
        <Slider
          id="react-sync"
          class="wide"
          min={-300}
          max={300}
          step={10}
          from={0}
          text={`${react.offsetMs > 0 ? "+" : ""}${react.offsetMs} ms`}
          value={react.offsetMs}
          oninput={(e) => (react.offsetMs = Number(e.currentTarget.value))}
          onchange={(e) => void save({ offset_ms: Number(e.currentTarget.value) })}
        />
      </div>
      <div class="toggle-row">
        <Switch checked={react.rumble} onchange={(on) => void save({ rumble: on })}>
          <span class="label">Rumble a gamepad</span>
          <span class="detail">A connected controller shakes on big hits. Press a button on it once so Murmur can see it.</span>
        </Switch>
      </div>
      </details>
    {/if}
    {#if error}<p class="error" role="alert"><Said text={error} /></p>{/if}
  </section>
{/if}

{#if menu}
  <RowMenu x={menu.x} y={menu.y} {items} onClose={() => (menu = null)} />
{/if}

<style>
  fieldset {
    min-width: 0;
    padding: 0;
    border: none;
  }
  fieldset:disabled {
    opacity: 0.5;
  }
  .setting :global(.wide) {
    margin-top: var(--space-3);
  }
</style>
