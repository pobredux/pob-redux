### Loot filter (PoE2 only, plugin)

Turn it on in Settings > Plugins to add a Loot filter sub-tab to Tools. It needs no build.

Customise NeverSink's MIT filter with seven strictness levels and nine visual styles, chosen in the
bar at the top. Labels are drawn in the game's font with the selected file's real colours and sizes;
a small bar and shape after a label show its beam and minimap icon. **Fit to my build** detects class,
equipped weapons, the main skill's weapon requirement and body armour type; the class button beside it
opens the type chips, where you change the choices or choose a class without a build. It prioritises
campaign gear of those types.

Type an item or item class in the search box to see where it lands in the filter. The first rows are
what happens to a normal drop; **Special versions** lists copies that another tier catches first, such as
ones with quality or extra sockets. For gear, choose the rarity and **Campaign** or **Maps** above the
results. Click a row to edit its tier on the right, which changes every item in that tier.
**Change only this item** makes a rule for that item alone, starting from its current look.
**Show in** (the section's name) closes the search and shows the tier in its list.

Or choose a section on the left, then select a tier. Loot sections come first, then the gear sections:
**Campaign gear** (area level 1 to 64), **Endgame gear** (rares, crafting bases, high mod tiers, exceptional
and chancing items) and **Hiding rules**, which hide the gear no other tier shows. Gear rows also show the
tier's conditions. Arrow keys move the selection; Space or the eye button shows or hides a tier. The panel on the right shows the
label on a dark ground, **Show** and **Hide**, and the look: text, border and background colour with
opacity, size, beam colour, minimap icon size, colour and shape, and sound; picking a sound or volume plays
the game's alert, and the speaker button plays it again. Each part has its own reset
arrow, and **Reset tier** restores the whole tier. A dot marks changed tiers and sections, and
**Only changed** lists just those.
**Your rules** holds named Show, Highlight or Hide rules with item names, item classes, rarity and
minimum item level. Edits keep as you type once the rule has a name and one condition; names that are
not known items are marked, because they may match nothing. Rules run top to bottom before NeverSink's,
the first match wins, and the arrows on each row change the order. **Remove rule** offers **Undo** for a
few seconds. **Ask the assistant** opens a starter prompt. These settings are global and persisted
separately from builds; build Undo does not restore them.

Every change is kept in the app; **Save to game** writes the file. Beside it, **Saved** means the game
file matches, and **Unsaved changes** means it is out of date. It writes the chosen file name (default
PoB Redux.filter) into the game folder; with several installs it picks the one played most recently.
The arrow beside it holds the file name, **Choose folder…** to remember another folder, and **Save as…**
to write any .filter file. In game, open Options → Game → Item Filter, select the file and reload.
Never write into OnlineFilters.

The app ships one NeverSink version. **Check for updates** at the bottom installs NeverSink's newest
release from GitHub without an app update; your edits carry over, and tiers the new version dropped
are listed with **Remove the edits**. Each style and strictness downloads once, then works offline.
For the assistant's tools and examples, read the loot-filters library topic.
