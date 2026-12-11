### Loot filter (PoE2 only, plugin)

Turn it on in Settings > Plugins to add a Loot filter sub-tab to Tools. It needs no build.

Customise NeverSink's MIT filter with seven strictness levels and seven visual styles. The preview
labels use the selected file's real colours and sizes. **Fit to my build** detects class, equipped
weapons, the main skill's weapon requirement and body armour type; toggle the type chips to change
the choices, or choose a class without a build. It prioritises campaign gear of those types.

Choose a section on the left, then select a tier in the compact list. Search for an item to jump to
its tier. Arrow keys move the selection; Space toggles visibility. The inspector shows the full item
list and edits text, border and background RGBA, font size, beam, minimap icon and sound inline.
**Reset** restores that tier. Change counters and **Only changed** help find your edits.
**Your rules** opens the rule editor for named Show, Hide or Highlight rules with BaseType, Class, rarity and item level;
**Ask the assistant** opens a starter prompt. First matching rule wins. These settings are global
and persisted separately from builds; build Undo does not restore them.

**Save to game** writes the chosen file name (default PoB Redux.filter) into the detected game
folder; **Choose folder…** remembers another folder. **Save as…** writes any .filter file. In game,
open Options → Game → Item Filter, select the file and reload. Never write into OnlineFilters.
The pinned source downloads once per style and strictness, then works offline. For the assistant's
tools and examples, read the loot-filters library topic.
