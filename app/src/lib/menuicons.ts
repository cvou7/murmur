// The icon of each context-menu item. One list for every menu in
// the app, so the icons stay one family and a new item gets its icon in one
// place. An item can still name its own `icon`. Choices from a set show a
// check mark instead, and an on/off item shows its switch, as before.

import type { ComponentProps } from "svelte";
import type Icon from "../components/Icon.svelte";

export type MenuIconName = ComponentProps<typeof Icon>["name"];

const RULES: readonly [RegExp, MenuIconName][] = [
  [/^Sleep timer/, "history"],
  [/^Remove from queue/, "playlist-remove"],
  [/^Save image/, "download"],
  [/^Copy/, "copy"],
  [/^Cut/, "cut"],
  [/^Paste/, "paste"],
  [/^Select all/, "check"],
  [/^Play next/, "play-next"],
  [/^Play/, "play"],
  [/^Add to queue/, "queue"],
  [/^(New playlist|Add to playlist)/, "playlist-add"],
  [/^New folder/, "folder-add"],
  [/^Move to folder/, "folder"],
  [/^Top level/, "folder-out"],
  [/^(Show in folder|A folder)/, "folder-open"],
  [/^(Share with friends|Join a shared playlist)/, "friends"],
  [/^Import playlist from link/, "link"],
  [/^Add a source/, "link"],
  [/^Add (an alias|a producer)/, "plus"],
  [/^Import/, "import"],
  [/^Save as playlist/, "playlist-add"],
  [/^Make a Murmur copy/, "playlist-add"],
  [/^Add all to playlist/, "playlist-add"],
  [/^Add all to library/, "plus"],
  [/^Save to library/, "plus"],
  [/^Remove .*listen later/, "later-off"],
  [/^Save .*for later/, "later"],
  [/^(Remove from (this )?(playlist|list)\b|Leave out)/, "playlist-remove"],
  [/^(Mark a|Edit) highlight/, "highlight"],
  [/^Remove (all )?highlight/, "trash"],
  [/^(Remove from library|Remove from History|Delete)/, "trash"],
  [/^Add (to library|a link|another name)/, "plus"],
  [/^Start a mix/, "discover"],
  [/^(Keep in|Unpin from) /, "pin"],
  [/^Download/, "download"],
  [/^Organize/, "organize"],
  [/^Rate/, "star"],
  [/^Count in album score/, "disc"],
  [/^Don't scrobble/, "scrobble-off"],
  [/^Don't show on Discord/, "discord-off"],
  [/^Battle/, "battle"],
  [/^Go to artist/, "artist"],
  [/^Go to album/, "disc"],
  [/^(Show in|In playlists)/, "playlist"],
  [/^Song info/, "info"],
  [/^More$/, "more"],
  [/^Open on/, "external"],
  [/^Open$/, "forward"],
  [/^Open the /, "forward"],
  [/^Done/, "check"],
  [/^(Rename|Edit tags|Edit description|Add description)/, "edit"],
  [/^(Edit|Find new) lyrics/, "lyrics"],
  [/^Export/, "export"],
  [/^Look up again/, "retry"],
  [/^Look again/, "retry"],
  [/^Remove my pick/, "undo"],
  [/^Pick a video/, "link"],
  [/^Look up metadata/, "tag"],
  [/^Look up lyrics/, "lyrics"],
  [/^Find another copy/, "search"],
  [/^Locate/, "locate"],
  [/^Stop after/, "stop"],
  [/^Sound…/, "equalizer"],
  [/^Search with/, "search"],
  [/^Use a YouTube or SoundCloud link/, "link"],
  [/^Same song/, "check"],
  [/^Not (the same song|for me)/, "close"],
  [/^(Change picture|Choose a picture)/, "image"],
  [/^Remove picture/, "trash"],
];

/** The icon for a menu item's label, or null when no rule covers it. */
export function menuIcon(label: string): MenuIconName | null {
  for (const [re, name] of RULES) if (re.test(label)) return name;
  return null;
}
