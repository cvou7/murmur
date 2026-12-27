<script lang="ts">
  // What's kept out of Last.fm and ListenBrainz and, as a separate
  // list, off the Discord profile: single songs (from the song
  // menu), playlists (from the playlist's menu) and library folders (added
  // here). Their plays still go into Murmur's own play log; they're just never
  // sent or shown, now playing included.
  import { isTauri } from "@tauri-apps/api/core";
  import { usePrivacy, type Privacy } from "../lib/privacy.svelte";
  import { usePlaylists } from "../lib/playlists.svelte";

  /** One of the two lists, or both. */
  let { scope }: { scope?: Privacy["scope"] } = $props();
  const privacy = usePrivacy();
  const playlists = usePlaylists();
  let newFolder = $state<Record<string, string>>({});

  const playlistName = (id: number) => playlists?.list.find((p) => p.id === id)?.name ?? `Playlist ${id}`;

  async function addFolder(list: Privacy) {
    let path = (newFolder[list.scope] ?? "").trim();
    if (!path && isTauri()) {
      const { open } = await import("@tauri-apps/plugin-dialog");
      const chosen = await open({ title: list.scope === "discord" ? "Keep a folder off Discord" : "Keep a folder out of scrobbles", directory: true });
      if (typeof chosen !== "string") return;
      path = chosen;
    }
    if (!path) return;
    await list.set("folder", [path], true);
    newFolder[list.scope] = "";
  }

  const total = (list: Privacy) => list.list.songs.length + list.list.folders.length + list.list.playlists.length;
</script>

{#each (privacy?.all ?? []).filter((l) => !scope || l.scope === scope) as list (list.scope)}
  <section aria-labelledby={`privacy-heading-${list.scope}`}>
    <h3 id={`privacy-heading-${list.scope}`}>{list.text.menu}</h3>
    <p class="hint">
      {#if list.scope === "discord"}
        Nothing listed here is shown on your Discord profile. Add songs and playlists from their menus, and folders below.
        This list is separate from “Don't scrobble”.
      {:else}
        Nothing listed here is sent to Last.fm or ListenBrainz. Murmur still counts the plays. Add songs and playlists from
        their menus, and folders below.
      {/if}
    </p>

    {#if total(list) === 0}
      <p class="detail">Nothing is kept out.</p>
    {/if}
    {#if total(list) > 0}
      <ul class="entries">
        {#each list.list.folders as f (f)}
          <li>
            <span><span class="kind">Folder</span> {f}</span>
            <button class="text-button" aria-label={`${list.text.again} ${f} again`} onclick={() => list.set("folder", [f], false)}>Remove</button>
          </li>
        {/each}
        {#each list.list.playlists as id (id)}
          <li>
            <span><span class="kind">Playlist</span> {playlistName(id)}</span>
            <button class="text-button" aria-label={`${list.text.again} ${playlistName(id)} again`} onclick={() => list.set("playlist", [id], false)}>Remove</button>
          </li>
        {/each}
        {#each list.list.songs as s (s.id)}
          <li>
            <span><span class="kind">Song</span> {s.title}{#if s.artist} · {s.artist}{/if}</span>
            <button class="text-button" aria-label={`${list.text.again} ${s.title} again`} onclick={() => list.set("song", [s.id], false)}>Remove</button>
          </li>
        {/each}
      </ul>
    {/if}

    <div class="add-folder">
      <input type="text" bind:value={newFolder[list.scope]} placeholder={isTauri() ? "Type a path, or press Add folder to pick one" : "Folder path"} spellcheck="false" aria-label={list.text.folderPrompt} onkeydown={(e) => e.key === "Enter" && addFolder(list)} />
      <button class="ghost" onclick={() => addFolder(list)}>Add folder</button>
    </div>
  </section>
{/each}

<style>
  .kind {
    margin-right: var(--space-2);
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
  }
  .add-folder {
    display: flex;
    gap: var(--space-2);
    margin-top: var(--space-3);
  }
</style>
