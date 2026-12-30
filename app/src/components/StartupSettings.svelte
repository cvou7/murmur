<script lang="ts">
  // Opening Murmur at sign-in. The desktop shell reads and writes it: it's
  // this PC's startup list, not something in the library. Shown only on
  // Windows.
  import Said from "./Said.svelte";
  import Switch from "./Switch.svelte";
  import { setStartup, type Startup } from "../lib/startup";

  let { startup = $bindable() }: { startup: Startup } = $props();
  let error = $state<string | null>(null);

  async function save(on: boolean, minimized: boolean) {
    const before = startup;
    startup = { ...startup, on, minimized };
    try {
      startup = await setStartup(on, minimized);
      error = null;
    } catch (e) {
      // The switches go back to what Windows has.
      startup = before;
      error = String(e);
    }
  }
</script>

<section aria-labelledby="startup-heading">
  <h3 id="startup-heading">Startup</h3>
  {#if !startup.installed}
    <p class="hint">Only the installed Murmur can open when you sign in, and this copy isn't it.</p>
  {/if}
    <div class="toggle-row">
      <Switch checked={startup.on} disabled={!startup.installed} onchange={(on) => void save(on, startup.minimized)}>
        <span class="label" data-words="boot autostart login startup">Open Murmur when you sign in to Windows</span>
        <span class="detail">It opens without playing anything.</span>
      </Switch>
    </div>
    {#if startup.on}
      <div class="toggle-row">
        <Switch checked={startup.minimized} onchange={(minimized) => void save(true, minimized)}>
          <span class="label">Start minimized</span>
          <span class="detail">On the taskbar, so it doesn't cover anything.</span>
        </Switch>
      </div>
    {/if}
  {#if error}<p class="error" role="alert"><Said text={error} /></p>{/if}
</section>
