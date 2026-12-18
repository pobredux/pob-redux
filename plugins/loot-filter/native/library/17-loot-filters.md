# PoE2 loot filters

Tools > Loot filter customises NeverSink's MIT filter. Settings are global, independent of builds
and build Undo. The app ships NeverSink 1.0.1a; **Check for updates** at the bottom of the tab installs
NeverSink's newest GitHub release (`source.tag` in `get_loot_filter`). It is not a live economy feed. No account upload.

Read `get_loot_filter` first: it gives settings, detected build fit, and groups with exact `type`
and `tier` ids, a `section` id matching the editor, shown state, real look, item count and up to five BaseTypes.
Use `section` (currency, uniques, waystones, fragments, gems, socketables, jewels, flasks, gold,
league, campaign, endgame, hiding) and BaseTypes together when finding an item such as Exalted Orb. Change only what the player
asked with `set_loot_filter`. It validates values and the UI refreshes immediately. Campaign gear is
area level 1 to 64, endgame gear is maps, and the hiding section hides gear that no earlier tier shows. To
see which tier catches one item, the player can type its name in the tab's search box.

- “Hide all magic rings”: `rules: {add: [{name: "Hide magic rings", action: "hide", classes:
  ["Rings"], rarity: "Magic"}]}`. Use real English Class and BaseType names. Arrays are OR within
  one condition; separate conditions are AND. Rules run in list order, before NeverSink's blocks.
- “Make exalts louder”: find the currency tier containing Exalted Orb. To change the whole tier,
  patch `tiers: {"currency|<tier>": {sound: {id: 2, volume: 300}}}`. To affect only exalts, add a
  Show or Highlight rule with `base_types: ["Exalted Orb"]` and that sound in `look`.
- “Show only my weapon type”: set `build_fit` with `enabled: true` and the detected weapons and
  armours (let the player adjust them). This affects tagged campaign weapon/armour rules only;
  unknown tiers and other groups stay unchanged. Selected types get a larger label and keep the
  source filter’s Show/Hide state; build fit never reveals something hidden by strictness.
- “Highlight this base”: add a Highlight rule. Its default look is large text, white border, beam
  and minimap star; explicit `look` fields override these defaults.

Strictness is 0–6, default 2 (Semi-strict). Very strict and above hide too much while levelling.
Styles: default, darkmode, vaal, aura, cobalt, mythic, zen, nebula, sunprism. Keep custom sounds out.

A tier override uses `type|tier`, applies to all blocks sharing those tags, and can set `show`,
`text`, `border`, `background` (four RGBA integers 0–255), `font_size` (18–45), `beam` ({colour,
temporary}), `icon` ({size 0–2, colour, shape}), and `sound` ({id 1–16, volume 0–300}). Effects also
take `"none"`; null resets a field or a whole tier to the source. Rules use the same fields inside
`look`, with optional rarity and min_item_level. Filter strings have no escaping: rule names,
BaseType and Class values cannot contain quotes or backslashes. Use `rules.add`, `rules.replace` (by existing name)
or `rules.remove` (names), or an ordered array to replace the whole list. Preserve unrelated rules.

Call `save_loot_filter` only when asked to save/install; give an absolute .filter path for Save as,
or omit it for the detected/remembered game folder. If missing, ask the player to open the arrow beside
**Save to game** and use **Choose folder…**. Tell them: Options → Game → Item Filter, select the filter, then reload. Never use
OnlineFilters. The saved header includes NeverSink's MIT notice and PoB Redux credit. `saved.current` in
`get_loot_filter` says whether the last saved file still matches the settings; `orphans` lists tier
edits the current NeverSink version no longer has.
