<script lang="ts">
  // The site a page comes from, as a small quiet mark instead of its name
  // : gray, taking the site's own color on hover.
  // `active` marks the source the page is showing. "local" is the library
  // (a library artist's page, and files with no link in the
  // Source column): a folder.
  import type { Site } from "../lib/types";

  let {
    site,
    active = false,
    size = "md",
    named = true,
  }: {
    site: Site | "local";
    active?: boolean;
    size?: "sm" | "md";
    /** False when something around it already says the site (a button's tooltip). */
    named?: boolean;
  } = $props();
  const label = $derived(site === "soundcloud" ? "SoundCloud" : site === "local" ? "Your library" : "YouTube Music");
</script>

<span class="site-icon {size} {site}" class:active title={named ? label : undefined}>
  <!-- The cloud is wider than tall, so its box is too, keeping it centered. -->
  <svg viewBox={site === "soundcloud" ? "1 5 23.5 14" : "0 0 24 24"} role={named ? "img" : undefined} aria-label={named ? label : undefined} aria-hidden={named ? undefined : "true"}>
    {#if site === "local"}
      <path class="fill" d="M3 7A1.5 1.5 0 0 1 4.5 5.5h4.4l2 2h8.6A1.5 1.5 0 0 1 21 9v8.5a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 3 17.5Z" />
    {:else if site === "soundcloud"}
      <path class="fill" d="M11 8.2a5.6 5.6 0 0 1 9.6 3.4A2.9 2.9 0 0 1 20.2 17.4H11Z" />
      <path class="bars" d="M9.2 9v8.4M7.4 10.2v7.2M5.6 11v6.4M3.8 12.2v5.2M2 13.8v2.6" />
    {:else}
      <!-- One shape: the ring and play mark are holes, so whatever is behind shows through. -->
      <path
        class="fill"
        fill-rule="evenodd"
        d="M1 12a11 11 0 1 0 22 0a11 11 0 1 0-22 0ZM5.35 12a6.65 6.65 0 1 0 13.3 0a6.65 6.65 0 1 0-13.3 0ZM6.65 12a5.35 5.35 0 1 0 10.7 0a5.35 5.35 0 1 0-10.7 0ZM10.2 9.4v5.2l4.4-2.6Z"
      />
    {/if}
  </svg>
</span>

<style>
  .site-icon {
    flex: none;
    display: inline-flex;
    color: var(--color-text-tertiary);
    transition: color var(--duration-fast) var(--ease);
  }
  .md svg {
    width: var(--site-icon);
    height: var(--site-icon);
  }
  .sm svg {
    width: var(--icon-sm);
    height: var(--icon-sm);
  }
  .active {
    color: var(--color-text-secondary);
  }
  .youtube:hover {
    color: var(--color-site-ytmusic);
  }
  .soundcloud:hover {
    color: var(--color-site-soundcloud);
  }
  .fill {
    fill: currentColor;
  }
  .bars {
    fill: none;
    stroke: currentColor;
    stroke-width: 1.2;
    stroke-linecap: round;
  }
</style>
