# Using PoB Redux

How the app the user is in works: where each feature is, what the buttons are called, and the
shortcuts. Read this for any question about the app itself. PoB Redux runs Path of Building's
calculations, but its layout, menus and buttons differ from the original Path of Building, so never
describe the original's interface as this app's. Each message says which tab or page is open.

Labels below are the English ones. The user may run the app in another language. "Ctrl" is Cmd on
macOS.

## Window layout

- **Title bar**, left to right: the PoB Redux logo and name (clicking it also opens the Builds
  page; a narrow window hides the name first), then
  **Builds** at the right end of that cell, above the sidebar when it is on the left (a folder icon; click it or press Ctrl+O to open the Builds page; it is highlighted
  while that page is open, and a narrow window shows only the icon), a short divider, the tabs, **Search** (Ctrl+K; only its magnifier
  icon when the window is narrow), the **Settings** gear
  (Ctrl+,), and the window buttons (on macOS, the system's own buttons at the top left).
- **Sidebar** on the left by default: build name (click to rename; a dot means unsaved, Ctrl+S saves), a refresh
  icon on a build that came from an account character (updates it from the account; signed out, it opens the
  Builds page to sign in; the menu then has **Undo the update**), the
  loadout dropdown (the mouse wheel over it steps to the next or previous loadout) and a menu with New, Copy, Rename and Delete loadout,
  **Manage loadouts…**, Rename build and **Close
  build** (also in Search; asks first if there are unsaved changes, then opens the Builds page with
  a blank build; the next start does not reopen a closed build), the main-skill switcher (a triggered
  skill such as Elemental Expression or a meta gem's spell lists **Triggered by**: **Automatic**, the skill
  that triggers it most often, or a skill you pick; the build saves the pick)
  and, for a minion skill, the minion switcher (its last entry is **Manage spectres…** or **Manage
  beasts…**), the enemy picker (the enemy the damage is measured against, PoB's default a level 82
  pinnacle boss; clicking it opens the **Enemy** dialog with the enemy type, your resistance penalty by act and,
  in PoE 2, a searchable list of every boss with its level, armour, evasion and resistances from the game files,
  opened at the current act's bosses; for a character at campaign level the dialog offers **Use Act N settings**,
  which picks a normal monster at their level and that act's penalty. Picking a boss sets "Is the enemy a Boss?",
  the enemy level, armour, evasion and resistances on the Config tab and the penalty of its area; editing any of
  those by hand drops the boss name, and picking an enemy type resets them to PoB's defaults), then stat cards (Offence, Skill, Attributes, Resources, Mitigation, Resistances, Misc, Full DPS,
  Warnings, Not counted). Cards collapse, can be dragged or moved with Alt+Up/Down, and "Reset
  order" restores them. Hover a stat for its breakdown; click to pin the breakdown, and click the
  stat again or **Close** to unpin it. While one is pinned, hovering another stat previews its
  breakdown after a short pause. The sidebar
  collapses automatically on the Builds page and on views that do not use the build, such as Tools' Atlas,
  and restores on the other tabs unless it was already collapsed. The sidebar is a card with a gap
  around it. The panel icon at the right of its header (or Ctrl+B) hides it and leaves a narrow
  card at that edge with the main DPS, Life or Energy Shield, and EHP; hover a number for the
  full value. On the Tree tab the card floats over the tree, which fills the space under it. Hovering that card opens the whole sidebar over the view until the pointer
  leaves, a click outside, or Escape; clicking the card or Ctrl+B brings the sidebar back. The build
  menu's **Move sidebar to the right** (or **to the left**) swaps it to the other side of the window, and so
  does dragging its header there; the assistant panel always opens on the opposite side. The build
  menu's **Open sidebar in a window** moves the whole sidebar into its own window. That window's dock
  button puts it back, and it reopens on the next start if it was open.
  A loadout is a passive tree plus the item set, skill set and config set it uses. The loadout
  dropdown opens all four; it reads "Boss, other sets" while a set the open loadout does not use is
  open. New and Copy loadout make separate sets of every kind.
  The build menu's **Manage loadouts…** (also in the Tree tab's tree menu, and **Manage sets…** in the
  set menu of the Items, Skills and Config tabs) opens the **Loadouts** dialog. Its **Loadouts** tab has
  one row per tree with its class, points, an older tree's version, and a dropdown each for its item
  set, skill set and config set: pick any set to use or share it, a copy of a set, or an empty set. A
  set several loadouts use says "Shared with". A missing set reads "No item set" (or skill or config).
  The **Item sets**, **Skill sets** and **Config sets** tabs list every set with the loadouts that use
  it, or **Not in a loadout**, and the skill whose minion wears it; **Use in…** gives a set to a
  loadout. Each row has rename, copy and delete, and the button at the top right adds a loadout or a
  set. A set a loadout uses cannot be deleted. Tick rows and **Delete selected**. Nothing changes
  until **Apply**, which makes every change with one recalculation; Cancel drops them. Deleting a
  loadout deletes the sets only it uses, and renaming it renames its own sets of the same name.
  Two loadouts cannot share one tree: copy the loadout and share its sets.
  In the build file a link is a {1} tag in the names, as PoB reads it; the app hides the tags and adds
  them when names alone cannot say which set a tree uses. Rows saved for a .build export follow the
  renamed trees and sets.
- **Status bar** at the bottom: engine state, PoB version, the latest notice, the
  **Assistant** icon (Ctrl+L) and a Discord link.
- **Toasts** at the bottom right. Errors show as a toast that closes itself after a few seconds
  (longer for longer messages); pointing at it keeps it open, and its x closes it. On Windows, if
  the window's web view crashes, the window reloads itself with the build still open and says "The
  window crashed and was reloaded", with **Open diagnostics** for a report (when Windows blocked a file from loading into the window, the toast
  names it); a second crash within two minutes stays on the error page. When Microsoft WebView2 has
  stopped updating, "WebView2 is out of date" offers **Get WebView2**; closing it hides it until
  the version changes.
- **Search** (Ctrl+K) finds commands, passives, items, skills, config options, calculations and
  saved builds. Its last entry sends the typed text to the assistant.

## Tabs

All tabs exist in both games. They are disabled until a build is open. Builds is a page, not a
tab: open it with **Builds** before the tabs, Ctrl+O or Search.
Ctrl+1 to Ctrl+9 open Overview, Tree, Skills, Items, Calcs, Config, Notes, Party and Tools.
Compare has no shortcut. Ctrl+Tab cycles tabs (Control+Tab on macOS too).
Mouse buttons 4 and 5, or Alt+Left and Alt+Right (Cmd+[ and Cmd+] on macOS), go back and forward
through the tabs, pages, Builds and Settings visited before. A tab in its own window is skipped.

Right-click a tab for **Hide tab**, and **Show hidden tabs** to bring them all back; Settings >
Appearance > **Tabs** turns each one on or off. A hidden tab still opens from links, Search and its
Ctrl shortcut, shows in the bar while it is open, and is skipped by Ctrl+Tab.

Any tab can move to its own window: drag it out of the title bar and drop it, or
right-click it and choose **Open in new window**. The window shows only that tab, without the
sidebar, and stays in step with every other window. Its tab in the main window shows a small arrow;
clicking it brings the window forward, and right-click offers **Show window** and **Dock in the main
window**. The window's dock button (or closing it) puts the tab back. Torn-off windows reopen where
they were on the next start. In a torn-off window Ctrl+S saves and Ctrl+Z and Ctrl+Y undo and redo
the tree.

### Custom layout

Settings > Appearance > **Custom layout**, or right-click a tab and choose **Use custom layout**,
replaces the tabs with pages. A page shows one or more views side by side, such as Tree next to
Items, or single sections of a tab, such as the Overview gear panel next to one Calcs section. It starts with one page per tab, each holding that tab's view, so nothing moves until the user
changes a page. The sidebar stays on its side unless the page holds the whole sidebar. Each game keeps its own pages.

- **Pages**: the title bar shows the pages in place of the tabs. Ctrl+1 to Ctrl+9 open the first nine
  shown pages and Ctrl+Tab cycles them. Drag a page along the title bar to reorder it. Right-click a page for **Add view** (opens the picker and puts
  the choice along the page's right edge, with an equal share of the width), **Rename**, **Move left**, **Move right**, **Hide page**,
  **Show hidden pages**, **Reset to default** (for pages that started as a tab), **Copy layout code**,
  **Paste layout code**, **Open in new window**, **Delete** and **Turn off custom layout**. A hidden page keeps its arrangement; Settings >
  Appearance > **Pages** turns each page on or off. While editing, double-click a page to rename it.
- **Right-click menu**: right-click a group of views (its strip of view tabs, any empty part of it,
  or anywhere in it while editing) for **Add view here…** (stacks it in the group), **Add view to
  the right…**, **Add view below…**, **Remove <view> from the page** and **Arrange this page** or
  **Done arranging**. This works outside editing too. Views with their own right-click, such as the
  tree canvas, keep it, and selected or editable text keeps the normal menu. On an empty page,
  right-click for **Add view**.
- **Editing**: the pencil after the pages starts editing. **Done** ends it, and **+** (New page) adds
  an empty page. While editing, each group of views shows a strip of view tabs. Drag a view's tab
  onto the middle of another group to stack it there, or onto an edge to put it beside, above or
  below. The x on a view's tab removes it from the page, and + opens a picker: tabs on the left, then
  **Whole tab** and that tab's sections on the right, with a search field for both. A view or section
  appears at most once on a page (the picker ticks the ones already there) but can be on several
  pages. Outside editing, a group with more than one view keeps its strip to switch between them.
- **Resizing**: drag the line between two groups to resize them, in or out of editing; arrow keys
  move a focused line. A dragged line snaps to halves, thirds and the lines of other groups; holding
  Ctrl (Cmd on macOS) during the drag reverses this, and Settings > Appearance > **Snap dividers**
  turns snapping off by default.
- **Narrow groups**: when a page holds more views than the window has room for, the groups shrink to
  fit and a group scrolls sideways to reach the rest of its view. A fade on a group's edge means more
  is hidden that way, and a thin scrollbar along its bottom can be dragged. Hold the middle mouse
  button and drag to pan it, or hold Shift and turn the wheel.
- **Sections**: Overview's Summary, Gear, Skills, Build health, Defences and Passives panels; the Items tab's
  **Equipment**, **Item slots**, **Items in build**, **Jewel sockets** and **Item database** cards plus **Item tools**
  (its toolbar). These share the open item: one clicked in Equipment opens in the page's Item database. When
  the page has no Item database, it opens on another page that has one, or in the whole Items tab. Also each
  Calcs section plus **Skill and buffs** (the skill, mode and buff bar); each Config section plus
  **Config sets** and **Custom Modifiers**; Tools' **Optimize** and **Regex**, and Optimize's Review,
  Gear, Skills and Tree columns; Overview's **Saved regex** panel; and the
  sidebar's stat cards (Minion, Offence, Skill, Attributes, Resources, Mitigation, Resistances, Misc,
  Full DPS, Warnings, Not counted), plus **Whole sidebar** (build name, loadout, main skill and every
  card). A page that holds the whole sidebar hides the left one. A section shows the same data as its tab, and changes made in it
  (a config option, the Calcs skill) apply to the build. Hovering a stat in a sidebar card opens its
  breakdown beside the group, and a click pins it. A section with nothing for the open build says so.
- **Views not on the page**: when something opens a view that the page does not hold (Search, the
  assistant, a link), another page that holds it opens. If no page holds it, the page area shows that
  view alone with **Back**, which returns to the page.
- **Windows**: a whole page can move to its own window: drag its tab out of the title bar, or choose
  **Open in new window**. That window has its own pencil and **Done**. The last page in the main
  window cannot move out. Single tabs do not tear off while the custom layout is on; turning it on
  docks them.
- **Reset pages** (Settings > Appearance, next to the switch) returns every page to the default tabs
  and removes added pages.
- **Layout codes**: **Copy layout code** puts the page on the clipboard as one line of text that starts
  with `pobredux-layout:`, to paste into Discord or a guide. **Paste layout code** reads such a code from
  the clipboard, also inside other text, and adds it as a new page. Views that do not exist in this app,
  such as one from a plugin that is off, are left out.
- **Settings file**: Settings > General > **Export settings** and **Import settings** carry the pages of both
  games to another PC; see Settings.

### Builds

- Header: **My builds** and **Community** switch the page between your own files and builds other
  players shared. The app remembers the choice. With **My builds**: the search box "Search name, skill, unique,
  passive…" (Ctrl+F), **Import** (a code, a link or a file) and **New build**
  (Class, Ascendancy, Level, then **Start**). In PoE2, while a preview tree is out, the class row also
  shows the classes only that tree has (Duelist and Shadow for 1.0), tagged "1.0 preview"; picking one starts
  the build on the preview tree.
- **PoE 1** and **PoE 2** at the top of the left column, in both views, switch the game. Switching
  restarts the engine, stays on the Builds page and lists that game's builds, characters and
  community builds. Each game keeps its own open build: the other game's last build reopens, and
  switching back reopens this one with any unsaved changes. Search also has "Switch to Path of
  Exile 1" (or 2).
- The left column is resizable in both views: drag its right edge (or focus it and use the arrow keys);
  double-click the edge to reset the width. The app remembers it.
- **Community** shows the open game's shared builds from api.pobredux.com. Browsing needs no
  sign-in. The header has "Search community builds…" (Ctrl+F) and **Share current build**. The search
  finds builds where every typed word starts a word in the title, class, ascendancy, tags, author,
  skills, supports, uniques, weapon, passives or notes ("light arr" finds Lightning Arrow). From two
  letters, a list under the box suggests matching classes, ascendancies, tags and build contents;
  picking one (click, or arrow keys and Enter) clears the text and adds it as a filter. Enter without
  a pick searches at once; Esc closes the list. Left column: **Browse** and **My shared builds**,
  "Filter" (patch, class and ascendancy dropdowns; the patch list shows each patch's build count, and the
  x clears all three), "Tags" (click one
  to filter, again to clear), then build contents like poe.ninja: **Main skill**, **Main skill
  supports**, **All skills**, **Spirit skills** (PoE2), **Unique items**, **Keystones**, **Notable
  passives**, **Anoints** and **Weapons**. Each lists the most common values among the builds the
  current filters show, with the share of builds as a bar and a percentage. Click a value to filter,
  again to clear; **Show all** lists every value with a "Find in…" box, and the x clears that group.
  Several values in one group must all be in a build, except Main skill and Weapons, where any of them
  matches. Up to 20 values at once. Active values show as chips above the list (click to remove).
  Middle: builds with main skill, votes and last update; the sort dropdown has
  **Newest**, **Most votes** and **Recently updated**, plus **Best match** while there is search text
  (the default then; clearing the search returns to the order chosen before); **Load more** at the end. Right: the
  selected build's title, author, patch and tags, then **Open build** (replaces the open build, asking
  first if it has unsaved changes), the vote button, **Copy code**, in PoE2 **.build file…** (saves
  the build for the game's Build Planner without opening it, credited to its author) and
  **Report**. Your own
  builds also show **Replace with current build** (adds a new version), **Edit details** and
  **Delete**. Below are collapsible sections: **Stats** (as the uploader's PoB saved them; opening
  the build recalculates them), **Notes** (paragraphs, and lists from lines starting with "-" or
  "1."), **Skills**, **Passives** and **Items** (chips; click one to filter by it) and **Versions**
  (starts closed). Click a section header to open or close it; a closed section shows a short
  summary, and the app remembers which sections are open.
- **Share current build** asks for a title, up to five tags and notes, then **Publish**. There
  is no league to pick: PoB builds don't record one, so each build is listed under its patch,
  taken from the passive tree version it uses (0.5, or 3.26 Ruthless for a Ruthless tree).
  Replacing the build updates its patch and its contents. Publishing reads the contents filters
  from the open build; the server keeps only names the build code backs up. Sharing, voting and reporting use the Path of Exile sign-in (the button
  left of **Import** under My builds); there is no separate community account. Signing out of Path of Exile also ends the
  community session. A build already shared by the same account is refused with **Show it**.
  Builds with several reports are hidden until reviewed. Stats are as saved by the uploader and
  are not checked by the server.
- The assistant reads a shared build with `read_build_source` (loaded through `find_tools`)
  without opening it: a PoB code, a link the Import box accepts, or a Maxroll or Mobalytics
  guide, whose export variants it lists first. Other sites and poe.ninja profiles are not read.
  Exported values are the source's, not calculated stats for the open build.
- **Import** opens a "Code or link" box: paste a share code, PoB XML or a link and click
  **Import**, or **Paste and import**. A line under the box says what the text is before you import: the class and
  level in a code, the site of a link, or that the code is cut off or the site is not supported. **Open file…** at the bottom of the box opens an
  .xml (Save then writes to that file) or, in PoE2, a `.build` planner file; Ctrl+K has it too, and a file
  dropped on the Builds page opens the same way. Links from pobb.in, pob.codes, Maxroll, Mobalytics,
  poe.ninja, poe2db, poedb, Pastebin and Rentry work. A Solved Exile link cannot be read directly: open the build there,
  use **Copy code** and paste the code. A Maxroll guide with several builds asks
  which one. A PoE2 Maxroll planner (`maxroll.gg/poe2/planner/...`) opens with the author's gear, runes, jewels,
  gems and tree; each gem, gear or tree stage in it becomes a loadout. It also keeps the author's order:
  **Path** on the Tree tab and the numbers beside gems on the Skills tab. A Mobalytics build, from the site's build list or an
  author's profile, offers its PoB code and its Build Planner files, one at a time,
  **Open all as one build** (each variant becomes a loadout) or **Save all** to the game's folder.
  A build imported from a link (also by the assistant's load_build), or opened from a site's Open in PoB button, gets a "== Based on ==" block in its Notes
  (title, site, page, build link); a build whose notes already carry one keeps that original credit. **Share current build** and **Replace with current build**
  then put that credit in the shared notes and need the "I have permission to share this build" tick.
- A PoE2 `.build` planner file has no item values and no attribute choices, so opening one fills them in
  and says so in the import messages: gear that lists stats as `#` (Maxroll's "Stat Priority") becomes example
  rares with each listed stat at its best tier for the build's level, rolled in the middle; "+5 to any
  Attribute" passives follow their node names, then the gems' and gear's attribute requirements; campaign
  rewards are taken up to the build's level. A file made on an older tree can skip a passive the new tree put
  between two of its own; the import adds it (up to two in a row) and lists it in the messages.
- Left column, in five sections. "Library": **All builds** (in PoE2 this includes the Build
  Planner files, marked "Build planner" in the Folder column) and **Recently opened**.
  "Characters": the signed-in account's characters, one entry per league with a count. Signed out,
  it asks you to sign in: **Sign in with Path of Exile** is at the top of the page, left of **Import**, and
  finishes in the browser. While it waits, "Characters" shows **Copy link** and **Cancel**. Signed in, your
  account name takes that button's place, with a dot when sign-in expires within a day. Click it for the days
  left before you must sign in again and **Sign out**. The Trader and Community sharing also offer sign-in. The arrows icon in its heading
  reloads the list (**List my characters**). The list is remembered between visits and restarts;
  clicking a league reloads it only when it is more than five minutes old. In PoE1 a realm
  dropdown (PC, Xbox, PlayStation) sits above the leagues. Only the signed-in account's own characters are listed. For anyone else's
  character, open it on poe.ninja and click **Open in Path of Building**, or copy the code under
  Import Code for Path of Building and paste it under **Import**. "PoB builds":
  the same folders the original PoB uses (Documents/Path of Building (PoE2)/Builds and
  Documents/Path of Building/Builds), one entry per folder (hover for new build here, rename,
  delete when empty; right-click for the same plus show in folder); the icons in its heading are new folder, show in folder (its tooltip shows
  the path), choose another folder and, after a change, reset. PoE2 only, "Build planners":
  **All .build files**, the game's own planner files, with show in folder, choose folder and
  reset icons. "Filter": class, ascendancy and main skill dropdowns, which list only what the
  builds here use, and an x that clears them.
- Search: every word typed must match. A word matches the build name, its folder, class,
  ascendancy or main skill, a skill gem in the build, a unique it wears (including socketed unique
  jewels) or an allocated notable or keystone. A number matches the level exactly. When a word
  matched something the row does not show, the row names it ("Unique Headhunter").
- Middle: the builds in the chosen entry, with **Clear filters**. The columns are Build, Main
  skill, Level, Folder (in All builds and Recently opened), Opened (when this app last opened the
  file) and Modified; click a column heading to sort by it, and again to reverse it. The app
  remembers the sort. Narrow windows hide Opened, then Folder, then Main skill. Click a
  build to see it on the right; double-click or Enter opens it. The **⋯** button at the end of a
  row opens the same menu as a right-click. A folder lists its subfolders first, with a build count: click one to
  expand it in place (the arrow keys also expand and collapse), double-click or Enter opens it.
  Expanded folders are remembered. While a filter is on, only folders with matches show, already
  expanded. In a subfolder the title is a path (Builds / a / b); click a part to go back up.
  Right-click a build for Open build, Copy code, Show in folder, Rename, Move to folder, Duplicate (makes
  "name copy" in the same folder and asks for a new name) and Delete. Right-click a Build Planner
  file for Open as a new build, Show in folder, Rename and Set author.
  Right-click a folder for Open folder, New build, Show in folder, Rename and Delete (only an empty
  folder, after a confirm). "Unsaved session" offers the last session's build, or a build closed with
  unsaved changes, with **Restore**, until another build is edited. Build
  Planner files are grouped by author; the person icon on a group sets the author on all of them,
  and the squares icon (groups of two or more) opens **Open as one build**: tick the files, and
  each becomes a loadout of one new build, in name order. A shared name part ("Act 1 - Titan",
  "Endgame - Titan") becomes the build name and the rest the loadout names. Opening a single
  levelling file (entries with level ranges) makes one loadout per level range ("Level 14-100"),
  with the last one open. A single passive that cannot connect to the tree becomes the amulet's
  anoint when the file has an amulet. Bind Spectre opens as PoB's spectre gem, and a gem tier PoB
  has no data for yet as the tier below; the import warnings say so.
  A league under "Characters" lists its characters (class art, name, ascendancy, level); click
  one to see it on the right, double-click or Enter imports it as a new build. A character with a saved
  build is marked "Saved", and double-click or Enter opens the newest one instead. The character the
  open build came from is marked "Current", and for it double-click or Enter updates the open build
  instead, which keeps its config, notes and other settings.
- Right: a selected character shows **Open saved build** with the file's name when there is one, **Import as a
  new build**, which starts from the live character without the saved build's loadouts and choices, and, when a build is open, "Update
  the open build" with checkboxes for the passive tree and jewels and for items and skills, then
  **Update**, followed by **Undo**. For the "Current" character, **Update** is the main button and
  **Import as a new build** comes after it. A new build starts with default config.
- Right: details of the selected build: Life, energy shield, effective HP and DPS as saved in the
  file, **Open build**, a Share row with **Copy code** and **Link** that share the saved file without
  opening it, then **Rename**, **Move to folder**, **Duplicate**, **Show in folder** and **Delete**. Save
  and export need the build open. With nothing open or selected, the panel shows the Save, Share and Export rows greyed out under "Open a build to save, share or export it." A Build
  Planner file offers **Open as a new build** (the file stays unchanged), **Rename** and **Set
  author**. With no build selected, or the open build selected, it shows the current build:
  **Close build** (top right; the same as the sidebar menu item), rename, author, **Save** (Ctrl+S), **Save as…** (Ctrl+Shift+S), **Copy code**, **Link** (uploads
  to the chosen site and copies the address), **XML…**, and in PoE2 **.build file…**, which saves
  to the game's Build Planner. Its dialog offers, when the build has more than one tree, item set
  or skill set, **This loadout**, **One file per row** or **One levelling file** (each row a level
  range, in order). The rows pair a passive tree, item set and skill set by name: PoB's loadouts
  first, else matching titles, then the same position. Edit a row's name or sets, **Add row**, the x
  to remove one, and **Reset rows**. A warning line lists gems PoB does not know and trees on an
  older version. The file follows poe.ninja's: a meta gem is written as the skill, with the skills
  it holds as its supports; skills granted by items, ascendancy nodes and Spear Throw are included,
  a weapon's basic attack only when it has supports; anointed notables and notables a jewel grants
  are passives, sockets a jewel adds are not. Jewels and attribute choices go into the game's hover
  text. When a tree has a levelling path (**Path** on the Tree tab), **Use the levels from the levelling path**
  gives each passive the level it is taken at, and keeps passives refunded later for the levels they are held;
  opening such a file here brings the path back. Gems get no levels from the pickup order. **Use the build's notes as the
  description** (colour codes and markdown removed, tables as "a | b" lines, links as "text (url)")
  and **Update the game's file when I save this build** are checkboxes; with the
  second on, each save writes the files again and moves files for removed rows to the Recycle
  Bin. **Stop updating** ends that. **Show** under "Current build" returns to it. With no build open and
  none selected, the pane shows only "Select a build to see its details."
- A build imported from the signed-in account remembers its character. The current build's
  details then show **Update from account**, which brings the open build up to date with the live
  character in one click, using the same tree, items and skills checkboxes, followed by **Undo**.
  Ctrl+K offers it as "Update build from account", and so does the refresh icon beside the build name in the
  sidebar. The update keeps the main skill, Full DPS ticks, labels, skill parts and gem pickup order of each
  skill the character still has, also when its supports changed. A build with no link yet, such as one imported
  by an older version, gets one from a single **Update** in a character's details. The
  `sync_character` tool does the same for the assistant and MCP clients.
- `pob://` and `pob2://` links (the "Open in Path of Building" buttons on build sites) open the
  build in the app.

### Overview

The top section shows the ascendancy's art behind the character name, the level and class line
(click it to change class or ascendancy), the main skill with its gem icon (hover for the gem tooltip, click to open it in Skills),
headline DPS and effective HP. Under them, four short lists: speed, crit chance, crit multiplier and hit
chance; life, energy shield, mana, spirit (PoE2), and Rage and Darkness (current / maximum), Nightguard or Runic Ward when the build has them;
fire, cold, lightning and chaos resistance; armour, evasion, life regen, energy shield regen and mana regen (armour,
evasion and ES regen only when above 0). When the main skill is a minion skill, the headline DPS falls back to the
minion's DPS and the first list shows the minion's speed, crit and hit chance. The class line's dialog has a
**Class** dropdown that changes the base class of the open build: a class that shares the start, or whose start the
tree already reaches, keeps every passive; one that starts elsewhere shows two choices, connect a path to its start
(it names the extra points) or reset the tree. A class change always refunds the ascendancy points. **Choose stats** at the top right
edits the four lists: remove a stat with its x, drag it by its name to reorder or move it to another
list (Alt+arrow keys with the name focused), **Add stat** picks from PoB's sidebar stats that this build has (at most six
per list), **Reset** returns a list to the default, and **Done** ends editing. A picked stat shows even at 0. The choice
is saved in the build file and travels with its share code; PoB itself drops it if the build is saved there.
Hover any number for its breakdown; click to pin it. Then movable panels: by default Skills and Build health under it,
and Gear, Passives, Defences and Saved regex in the right column. Gear shows equipped items, flasks and charms on the game's inventory panel with I / II weapon swap tabs (III with an additional weapon set) above
the weapons; right-click an equipped item for **Create regex…**, which opens the same dialog as on Items. Saved regex
appears once a regex is saved in Tools: each row has **Copy**, and clicking its name opens it in Tools to edit.
Gear and Skills can also be popped out into standalone overlay windows using the button in their header or by dragging the header outside the main window.
Right-click an item in the Gear overlay for **Create regex…**; the dialog opens in the main window.
The panel stays visible on Overview while popped out, and each overlay supports always-on-top pinning, an opacity slider, and click-through locking (toggled globally with Ctrl+Shift+O by default, or Cmd+Shift+O on macOS; configurable along with show/hide overlay hotkeys under **Settings -> Hotkeys**). The Defences
header shows the largest hit you survive (the smallest per-element maximum hit); the panel lists
each element's largest survivable hit, then evasion, armour, block, regen and movement speed. Build
health lists problems with an "Open <tab>" link to the tab that fixes them. Hover a problem for **Ignore**
to hide it for this build; it is saved in the build file and shows again if it gets worse. Ignored
problems collect under "<n> ignored" at the bottom of the panel, where **Show again** brings one back. Click a panel's header to collapse or expand it; the
app remembers which are collapsed. To move a panel, drag its header, or focus the header and press Alt with an arrow key.
"Reset layout" at the bottom right restores the default order.

### Tree

- **Path** (in the toolbar): the order to take the open tree's passives in. A PoE2 Maxroll planner import brings its
  author's order; for any other tree, **Start a path** makes one from what is allocated. The bar at the bottom has
  three modes. **Order**: click passives in the order to take them; each click moves that passive, and any that connect
  it, to come next, and clicking one already taken goes back to it. **Record**: click the tree as usual, starting from
  an empty tree if you like; new passives join the end and a refund becomes a respec step. **Delete path** removes it, and
  tree Undo brings it back. Outside Record, a passive you add still joins the end and one you refund leaves the path.
  **Follow**: steps through the tree by level. The tree shows what is taken by that level,
  green marks what to take next and red what to refund; the bar lists both, and clicking one finds it on the tree. Red ticks on the slider mark the levels with refunds.
  Clicking a passive goes to the level it is taken at. Passives cannot be changed in Follow or Order,
  and the stats stay those of the whole build. Esc closes it. Levels are worked out from passive points and campaign
  rewards. The path is saved in
  the build file and in PoB codes; Path of Building ignores it and drops it when it saves the build.
- Toolbar: the tree dropdown, with the passive points each tree uses in brackets, and New, Copy, Rename and Delete tree (the mouse wheel over it switches to the next or
  previous tree and keeps the zoom; open it and point at a tree, or move to it with the arrow keys, to see the stats switching to it changes, and for the same class the gold and points
  the respec refunds; Alt+click a tree, or Alt+Enter, to switch to it and pin the comparison in a panel on the tree, which then compares
  each tree you switch to with the one you were on; Esc or the panel's close button unpins it); **Compare** to overlay another
  tree (green to add, red to remove; in PoE1 a mastery's tooltip and effect picker show the effect the
  compared tree takes); in PoE2, **Allocate into** All, I or II for weapon sets (III appears once the build has an additional weapon set, such as Master at Arms' Manifold Master); the
  ascendancy button (shows the current ascendancy, or "Choose ascendancy"; click it to change
  class or ascendancy, the same dialog as on Overview, and the tree then centres on the new ring); the
  level box with **auto**; points used; the search box (Enter jumps; every word must match the name, a stat line or the type, as in PoB:
  `"up to" notable`, `cold|fire`, `(cold|fire).damage`, or `oil: amber` for anoint recipes; a comma means or, as in `area, stun`;
  a word found nowhere on the tree falls back to typos, initials and short forms: `atack`, `aoe`, `dmg`; matches keep their colour and get a pink ring while the rest of the tree turns grey, except the build's own nodes and paths; the x in the box clears it, as in the search boxes on the other tabs); three view icons: centre on the
  class start (h), centre on the ascendancy ring (a; greyed out until an ascendancy is chosen) and
  **Fit** (f); **Undo**, **Redo**; the last-change chip (shows the latest allocation, removal or weapon-set move with its node icon and opens the session history list with jump-to-node, expandable multi-node steps, stat deltas and **Clear**); the tree link menu (**Import link** for a pathofexile.com tree URL,
  **Export link**); **Stat differences** (Ctrl+D); **Power** (p) with **Report** (r); the unallocated
  nodes menu (u cycles it): **All nodes**, **Fade unallocated** or **Hide unallocated**. It hides or fades
  the nodes, lines and group art that this tree and the compared tree do not use. Hidden nodes show no
  tooltip and cannot be clicked; switch to Fade to plan new nodes. **Power** shows every node while it
  is on. The choice is saved for all builds.
- The Power stat list covers damage, defences, attributes, area of effect, stun, freeze, electrocute and pin buildup,
  and stun and ailment threshold (PoE1: area of effect and enemy stun duration). Buildup, area and stun duration gains
  show as a percentage of the current value. In **Report**, click a column
  header to sort by it: node name, per point, node value or points; click it again to reverse the order. With
  Offence/Defence, a third click goes back to both together, and **per point** / **node** picks which value the columns
  show. More rows load as you scroll. **Anointable**
  lists only notables that can be anointed.
- **Timeless** opens the timeless jewel search in both games. It reads left to right: the setup, the best seeds, and
  the chosen seed. On the left, pick the **Jewel**, the **Socket** and the **Conqueror**, then **What to rank seeds by**.
  **Damage**, **Survival** and **Both** measure what each effect of the jewel gives this build, then rank every seed by
  it; they need the socket allocated. **My weights** ranks seeds by the effects you tick and the weights you set, and
  works in any socket. In the other modes, tick an effect under **Must have** to require it, with **at least** a number
  of times. **Find seeds** starts the search.
- In the timeless search, **Best seeds** shows the exact change in damage and survival against what is in the socket.
  The jewel there now is the first row, marked **In this socket now**. Seeds that do the same thing share one row.
  **Trade** searches the best seeds in batches (Ctrl-click rows to choose them), and **Copy seeds** copies them.
- On the right of the timeless search, the map and the list show what the chosen seed changes; hovering a Notable on
  the map shows its new stats. Type a number in **Seed** to check a jewel you already have. **Add to items** puts that
  seed's jewel in the items, and **Put in socket** also puts it in the socket, replacing the jewel there; the socket
  must be allocated. For Undying Hate you can also set up to two **Desecrated** modifiers. The setup is saved with the
  build.
- In PoE1 the timeless search also covers the Abyss jewels: Festering Vengeance, Extinguishing Grasp, Baleful Dominion,
  Destructive Aspiration and Reclaimed Malevolence. They have no radius: each seed picks the passives it changes around
  the socket. Reclaimed Malevolence changes the allocated path from its socket to the class start and one Notable of
  the ascendancy, so its socket must be allocated.
- Tree versions: a tree on an older version shows a banner with **Convert this tree** (and **Convert all** when the
  build has several trees); converting keeps the old tree as a separate entry in the tree dropdown. In
  PoE2, when the next patch's tree is out as a preview, a tree on the current version shows a banner with
  **Try it on a copy**: it adds a copy on the preview version and switches to it, and the original tree
  stays in the dropdown. Passives whose path changed in the preview are dropped from the copy. The X
  hides the offer for that preview. A preview tree shows a banner saying nodes may change at launch and
  that choose-one nodes are not counted yet.
- Mouse: click a node to allocate or remove it; hold Shift to trace a path; right-click an
  attribute node to pick Strength, Dexterity or Intelligence; right-click an allocated mastery to
  change its effect; hover a jewel socket to see its jewel and radius.
- Choose-one nodes (PoE2 1.0 ascendancy notables such as Lessons in War, Threads of Chaos or
  Bannerlord): the tooltip of an unallocated one lists its options, and tree search finds it by an
  option's name or stats. Clicking one opens a menu of its options with their stats, and the node is
  allocated with the option picked. Right-click an allocated one to choose another option; its tooltip
  says so. A build saved without an option counts none of them: **Not counted** in the sidebar then says no option is picked.
  A choose-one node on the path to another node takes its first option. Nodes that belong to one option
  (the Master at Arms Warband notables after Lessons in War) show only when that option is picked;
  before a pick, blank placeholder nodes stand in for them. Nodes with unlock requirements stay hidden until
  every node they need is allocated, as in PoB: the Oracle passives on the main tree (frames in the Oracle
  style) need the Oracle ascendancy node The Unseen Path, and secret notables such as The Hollowkeeper need
  other notables. Hovering an unallocated The Unseen Path previews its passives in green.
- Campaign rewards (PoE2 1.0): the rewards the campaign gives sit around the class start as free nodes,
  as in the game. Click one to take it; it costs no passive point, and its tooltip says where the game
  gives it. A reward with a choice (the tattoos, Venom Draught, the Clan Relics and others) opens the
  same option menu as a choose-one node; right-click a taken one to change its choice. Importing a character
  takes the rewards and choices it earned, and a Build Planner stage takes the ones without a choice that its
  level has reached. A new build or tree starts with none, unless a default is set in Config > **Campaign rewards**,
  which also lists them all in one place. **Reset** keeps the rewards. Trees before 1.0 have no such
  nodes: convert the tree to 1.0 to add the rewards.
- Prospero's Coin sockets (PoE2 Assassin): two coin sockets sit under Prospero's Blade, as in the game. They
  light up once the Blade is allocated. Click one to pick a coin from the build's items, remove the one in it,
  or go to Items to add one; hovering shows the socketed coin. They are the Items view's Prospero's Coin slots.
- Attribute keys (as in Path of Building): hold 1 or I (Intelligence), 2 or S (Strength) or 3 or D
  (Dexterity) while clicking or right-clicking an attribute node to allocate it as that attribute, or
  to switch an allocated one. Attribute nodes along the traced path get the held attribute too. The
  attribute menu takes the same keys. Change them under **Settings -> Hotkeys**.
- Keywords: underlined words in a node tooltip are the game's keywords. Hold Alt over a node to keep
  its tooltip in place, then hover an underlined word to read the game's definition; definitions
  link further. Click a word to pin its definition; pinned ones stay after Alt is released, drag
  by their title, and close with their X or Esc. Only the current tree version of each game has them.
- Keys: + and - zoom, h centres on the class, a on the ascendancy, f fits, u shows, fades or hides
  unallocated nodes, / searches, Esc closes
  pinned keywords, then clears; Ctrl+Z and Ctrl+Y undo and redo on this tab.
- The toolbar floats over the tree, and the tree fills the space under it. The toolbar can dock at the bottom. In PoE2, Settings, Build and tree has "Ascendancy in the tree
  center".
- The tree draws on the GPU. If it draws wrong or flickers, turn off "Draw the passive tree on the
  GPU" in Settings, Build and tree; it then draws the slower way, redrawing patches after each zoom.
- If the tree feels slow: Settings, Build and tree, **Tree speed test**, **Run** (or "Test tree
  speed" in the command palette). A build must be open. The tree pans, zooms and hovers by itself
  for about 15 seconds (Esc stops it), then a dialog shows frames per second for each and **Copy
  report**, which copies the numbers with the system and graphics details for a bug report.

### Skills

**Pickup order** in the toolbar lists every gem of the open skill set in the order to pick it up while levelling,
across all its skills. Click gems under "Not in the order" to add them one after another, or **Add all**; drag a row or
use its arrows to move it, X to take it out, **Clear order** to start over. A PoE2 Maxroll planner import brings its
author's order when there is one. The number beside a gem in the gem table is its place. Each skill set has its own
order, saved with the build; Path of Building ignores it.

The skill set dropdown and its menu (New, Copy, Rename, Delete set, **Manage sets…**), **New socket group** (Ctrl+N), **Copy group**, **Paste
group**, default gem level and quality, a sort stat, and support filters. The left list holds the
socket groups, each with its skill's icon. A filled star marks the main skill's group; to change
it, hover another group and click its hollow star, or right-click it and pick **Set as main
skill**. Drag a group, or use its arrows, to reorder; Escape cancels a drag. In a narrow pane the list sits above the gems.
Right-click or Delete removes one. Groups PoB adds for a
mechanic, such as Thorns or the enemy explosion, show **Mechanic** in place of gem dots. Selecting
one lists the items, passives and skills that grant it, in place of the gem table; such a group
takes no gems and cannot be deleted. A weapon's default attack (Mace Strike, Bow Shot) carries the
granted mark, and selecting it names the weapon. In PoE2, empty hands give Punch, and a Talisman's default attack follows its Shapeshift
form: select the group and pick Maul (Bear), Shred (Werewolf) or Rend (Wyvern) beside **Form**. It starts as Shred unless the build already has one of the three. Each weapon set's
Talisman has its own form, and the group's supports stay when the form changes. A group used in only some weapon sets shows their
numerals in the list. PoB calculates a skill with the weapons and weapon set passives of its set: the
active set when the skill is in it, otherwise the first set it is in. When a build uses more than one
weapon set, each set remembers its own main skill: switch to a set, pick its main skill, and switching sets later
brings it back. The main skill menu in the sidebar has a **Weapon sets** section that shows each set's main skill and
switches to it. The choice is saved in the build file and in PoB codes; Path of Building ignores it. A set the skill cannot use is
greyed out, with the reason on hover. The right side edits the selected group: label, in PoE2
**Weapon set** I and II (III with an additional weapon set), Full DPS and Enabled checkboxes, the
skill's options (skill part, stages, minion, minion skill, and
**Triggered by** for the main skill when it is triggered; a PoE2 skill with several stat sets starts on one that deals
damage, such as the Second Slam of Rolling Slam, where Path of Building starts on the first, and each stat set or
skill part shows its DPS, or its average damage when it has no DPS, here and in the sidebar's main skill menu), and
the gem table, with each gem's icon. In a group an item or a passive grants, the skill's own level and quality
boxes are locked: the source sets them, and an item passes its quality to the skill it grants. PoE2 lowers an
item's skill to the highest level the character level and attributes allow; the level then shows in the warning
colour as the level in use over the level the item grants (such as 1/11), and its tooltip lists what the granted level needs. For Raise Spectre (and Companion in PoE2) the **Minion**
row has **Manage spectres…** (or **Manage beasts…**), which opens the build's library: add monsters
from the left list, remove them from the right, then **Save**. A gem can only use a monster that is
in the library. The gem adder
("Add a gem…") lists every gem that matches, with a **Valid only** toggle (on by default) that hides
supports that cannot apply to the group's skill, and an order select: **By name**, in PoE2 **By uncut gem level**
(earliest gems first), or **By Full DPS**,
**By Poison DPS** and the other "Sort by" stats, which scores each gem for the selected skill and
shows the change with its percentage. Picking a stat there also sets the toolbar's "Sort by" stat. The
gem table's worth column shows the same percentage. Hovering a gem in the list shows its tooltip at
the level and quality it would be added at, then "Selecting this gem will give you:" with the stat
changes, as in PoB; a support that cannot apply says so at the bottom. In PoE2 each row ends with the lowest uncut gem
that makes it, such as "Uncut Skill Gem (Level 9)"; lineage supports say Lineage, and gems nothing cuts say active or
support. The tooltip repeats the uncut gem with the level and attributes the gem needs at that level, or the level an
uncut support gem starts to drop at. The toolbar's support filters
(support type, legacy gems) also apply to it. It lists the supports that can apply to the group's skill first, then active gems (for meta gems and
gem swaps), then supports that cannot apply; an empty group lists active gems first. In a group with a
meta skill, the skills it can hold sort with the supports, and "Valid only" hides the rest. A group
granted by an item or a passive lists supports only, unless its skill is a meta skill such as the
Martial Artist's Hollow Form, which also lists the skills it can hold. The search matches names and tags ("support", "fire") and takes
PoB's tag filters: `:support:fire` keeps gems with both tags, `:-aura` drops a tag, and `:active`,
`:int`, `:str`, `:dex`, `:aoe` are short forms. In PoE1 a row
under the label sets **Socketed in** (the item the group's gems sit in, so they get its "socketed
gems" modifiers), shows that item's sockets with an **Optimise sockets** button that recolours them
to fit the gems, and picks the item's **Imbued support** (one per item; set Socketed in first).

### Items

- The toolbar sits in its own card on top. Below it, each section is a card in a column: **Equipment**, **Item slots**,
  **Items in build**, **Jewel sockets** (when the tree has any) and **Item database**. Drag a card by its header to
  move it up, down or to another column; drop it on the strip at the left or right edge to give it a new column (the
  strip shows only when the window is wide enough). With the keyboard, focus a header and press Alt+arrow keys. Click a
  header to fold the card. Drag the gap between two columns to resize them, and double-click it to reset the widths.
  **Reset layout** at the right end of the toolbar puts everything back; it shows only after a change.
- Toolbar: item set dropdown and its menu (New, Copy, Rename, Delete set, **Manage sets…**). Picking a set another loadout
  uses opens that loadout; picking one no loadout uses changes only the gear, and **Use in <loadout>** then gives it to
  the open loadout. The set dropdowns on Skills and Config work the same way. Also weapon set I or II (III with an additional weapon set), **Craft item…**, **New item from text**, **Paste
  item** (Ctrl+V), **Trader**, **Stat differences** (Ctrl+D).
- New item from text and Paste item read the game's Ctrl+C text and an item copied as text from the trade site's item
  popup.
- **Collect items** sits in the toolbar after Paste item and is off at every start. Its **Copied items** card shows in
  the Items in build column while Collect items is on or the list has items. While it is on, the status bar shows
  "Collecting items" and every item the player copies in game (Ctrl+C, or Ctrl+Alt+C for the advanced text) that PoB
  reads as an item lands in **Copied items**, newest first; other clipboard text and entries password managers mark as
  secret are skipped. Game items PoB cannot read (currency, runes, soul cores, essences and the like) are kept too when
  the copy has the game's full header (item class, rarity, name, separator) and PoB's data for the open game knows the
  name; their row shows the stack size (Scroll of Wisdom ×27) and has no preview. PoB's data does not name omens, waystones,
  tablets or uncut gems in PoE2, or maps, divination cards and sacrifice fragments in PoE1, so copying one of those adds nothing. The same text is kept once, a new
  stack size replaces that stack's row, an advanced copy replaces the plain copy of that item, and the list
  holds 100 items in memory until cleared, the game changes, or the app closes. Clicking a row opens it in the item preview; ✕ removes a row and
  **Clear** empties the list. The assistant reads the same list with get_copied_items (`kind: "game"` with the game's
  text and `stack` for game items).
- Craft item… picks rarity, type and base. Hovering a base in the Base list shows its tooltip and
  what equipping it would change.
- **Equipment** is the game's inventory panel with weapon set I/II swap tabs (and III with an additional weapon set).
  Small windows beside the weapons show the weapons of the sets not in use, and they work like any other slot.
  Charms 4 to 6, Prospero's Coins, Arm and Leg slots (PoE2), and item sockets and Grafts (PoE1) appear when the build has them:
  charms 4 to 6 in the charm frame, the rest in a section under the panel. The Overview's Gear card shows the same panel.
  Flasks and charms have a power button in the corner that turns their effect on or off. It shows on hover or keyboard focus,
  and stays visible on an item that is off, which is also greyed out.
  **Item slots** has a picker for every slot, and **Jewel sockets** one for every socket on the tree; the magnifier
  is **Buy similar**. Right-click a slot for Add unique, Add template, Craft item…, Create regex… and Remove from slot. Drag an equipped
  item, or an item from Items in build, onto another slot or slot row to move it there (the two
  items swap when each fits the other's slot); hold Ctrl (Option on macOS) while dropping to put a
  copy there instead, such as a second identical dagger for dual wielding. Slots the item fits light
  up while dragging; Esc cancels. **Create regex…**
  opens a dialog to build a 250-character in-game search regex for that slot's item base from PoB's
  live mod pool, with Rare/Stash mod-text mode, Magic crafting affix-name mode, optional non-explicit
  pools (Essence, Desecrated, Influenced, Veiled, Delve, Corrupted, Eldritch), one-click seeding from
  the equipped item, and a live paste-item tester. **Save** names the regex and keeps it in Tools >
  Regex and on Overview. In PoE1 the Mercenary sub-tab is always there. The Squire sub-tab
  (PoE2) appears for a Knight or a build with Summon Squire. It equips the Squire (melee weapons except Talismans,
  shields and armour) from items the character does not wear; that gear is its own item set named Squire. The
  Squire uses the melee attacks, warcries and marks socketed in Summon Squire, and its stats show there while Summon
  Squire is the main skill (**Set as main skill** does that). Config > "Different skills used in the past 8 seconds"
  adds its 20% more damage per skill. Wickerman shows when the build uses it. The Mercenary sub-tab sets the
  Mercenary's type, level and item set (it has a set of its own from the start; **Give it its
  own set** shows only while the character has that set open), equips its gear from items the
  character does not wear (uniques only in slots a
  Luminary passive unlocks; items the character wears are listed but cannot be picked), and adds its
  skills and their supports; the star makes a Mercenary skill the main skill, which shows the
  Mercenary's stats in the sidebar. A build without one gets
  **Add Order: To me!**. Hovering or focusing a jewel socket row shows a
  preview of the passive tree around that socket, with the radius of every socketed jewel.
- **Tattooed runes** (PoE2) appears under the equipment panel on the Character sub-tab when the Martial Artist passive
  **Runic Meridians** is allocated. It has the five sockets that passive adds (Helmet, Body Armour 1 and 2, Gloves, Boots). Each
  row picks a rune, and hovering a rune in the list shows how it would change the build's stats. Each item set keeps its own.
- **Items in build** lists every item; hover a row for **Equip**, **Edit** and delete.
- **Item database** has Uniques, Templates and saved templates, with search (Ctrl+F) and a type
  filter. **Equip** adds an item and equips it. Double-click a name (or press Enter on it) to open
  the item first: pick a variant, then **Add to build** without equipping, or choose a slot and
  **Add & equip**.
- Clicking an item opens its detail in place of the database; the close button brings the database back. The detail
  has quality, item level, prefixes and suffixes with tiers and rolls, modifiers, sockets, runes, anoints, corruption and more. In PoE2 it also has: **Base** on a unique that can be
  Runeforged or Runemastered; **Catalyst** on jewels as well as rings and amulets; **Sanctify…** on a rare that is not corrupted
  (a slider per modifier, 78% to 122%, and **Remove sanctification**); and **Vaal Unique Modifier…** on a unique, which adds one
  of the Vaal modifiers or puts it in place of a modifier you pick, and marks the item corrupted. The game does not say which
  unique can roll which Vaal modifier, so the list shows them all. Its header has **Save as
  template**, **Buy similar**, and a pop-out icon that opens the item in its own window. While that
  window is open, it switches to each item you click, equip or add. An equipped item has **Find
  upgrades on trade…**.

### Calcs

Every calculation PoB makes, in collapsible cards grouped under Offence, Defence and Other, with
search (Ctrl+F) and a mode (Unbuffed, Buffed, In combat, Effective DPS). When the skill has a
minion, the toolbar switches between **Player**, **Minion** and **Both**; Both shows the player's
cards and the minion's cards side by side (stacked in a narrow pane), each column with its own
buffs and its own breakdowns. Hover a value for its breakdown; click to pin it. In any pinned breakdown (here, on Overview and in the sidebar), hover
an item or passive name in the source column for its tooltip; click it to open the item on Items
or the passive on the tree. A table wider than its card, such as Skill Hit Damage with its damage
type columns, scrolls sideways with its row names kept in place: drag the thin bar under it, or
hold Shift and turn the wheel.

### Config

The config set dropdown and its menu, "Filter options…" (Ctrl+F), **Relevant only**, and PoB's options such as
enemy, charges and conditions. **Custom Modifiers** holds mod groups with **Browse…** for a mod
browser and **Add mod group**.

In PoE2 the **Campaign rewards** card lists every campaign reward of the open tree, the same nodes that sit around the
class start. Tick a reward, or pick an option for one with a choice. **Take all** takes the rest, with the first option
where none is picked; **Take none** clears them. **Start new builds with these** saves the current rewards and choices as
the default for every new build and new tree; it is an app setting, not part of the build. **Use my default** puts
the saved set on the open tree. Builds you open or import keep their own rewards.

In PoE2 the General section has three checkboxes for optional passive points. **Martyr of the First Edict**
(`martyrPassivePoint`, on by default) counts 1 more point towards the maximum and the Auto level from level 65.
Untick it for a character that has not claimed the point; its Auto level then goes up by 1.
**Expedition Logbook Rune** (`logbookPassivePoint`) and **Act 5 Fish** (`fishPassivePoint`) are off by default;
tick them for a character that has those points.

In PoE2 the **Impale** section works out impale damage. **Impale Source** (`impaleSource`) lists the build's
skills that store impale; no impale damage counts until one is picked. The attacks that extract it then gain
the damage in their hit and DPS. **Impale uptime %** (`impaleUptime`, 100 by default) is the share of hits
that find an impale to extract, and **Impales Extracted per Hit** (`impaleExtractionCount`) caps the number.
Other options appear only when something in the build uses them, such as **# of Impales on enemy** and
**# of Festering Wounds on enemy**. A source reads "unavailable" when its skill no longer stores impale. The
Calcs tab has an Impale section with the stored and extracted damage.

In PoE2 **Are you in Stealth?** (`conditionInStealth`) makes attacks count as Ambushing, which spends Darkness
for 2% more damage per point. **Darkness** (`multiplierDarkness`) sets how much the build has; empty means its
maximum, shown in grey. It appears only when the build has a source of Darkness. The DPS then assumes every use Ambushes, so
treat it as the opening hit unless the build re-enters Stealth each time. Ethereal Knives and thrown traps do not
Ambush. **Detonate used from Stealth?** makes traps Ambush, and **Is Eclipse active?** makes attacks count as
Ambushing at maximum Darkness. **Darkness spent in past 8s** feeds the passives that scale with it. The Calcs tab
has a Darkness section with the regeneration rate and the time to fill. **# of Shades in range**
(`multiplierActiveShades`) adds a Shade Echo at 50% less damage per Shade to Ambushing melee attacks, up to the
Shade Limit; for Nightmare's Shade Whip it is the number of demonic Shades. **Is the enemy Haunted?** and
**# of Shadowcloak stacks** appear when the build has a source of them.

These PoE2 options also appear only when the build has a source of them, and add nothing until they are set:

- **Shrine Buff** and **Second Shrine Buff** (`shrineBuff`, `shrineBuffSecond`) pick the active Shrine Buffs, for
  items such as The Hammer of Faith, which can keep two up.
- **Jade stacks** (`multiplierJadeStacks`) gives 1% additional Physical Damage Reduction per Jade, up to 10.
- **Do you have Agility?** (`conditionHaveAgility`) gives the benefits of Sprinting. **Do you have Defiler?**
  (`conditionHaveDefiler`) gives 10% more Physical Spell Damage.
- **Does enemy have Open Weakness?** (`conditionEnemyHasOpenWeakness`) makes the enemy take 20% more damage from the
  player, but not from minions. **Is the enemy paralysed by Neurotoxin?** (`conditionEnemyNeurotoxin`) makes it
  Immobilised and take 20% increased Chaos Damage.
- **Skill detonated by a Detonator?** (`conditionDetonatedByDetonator`) applies to Grenades and to explosions that
  Detonator Skills set off, such as the gas cloud of Gas Arrow.

### Notes

Free text for the build, with an **Edit** toggle. Notes save with the build. While editing, the toolbar
buttons format the selection or the lines it covers: **Heading** (press again for a smaller heading, a third
time to remove it), **Bold**, **Code**, **Bulleted list**, **Numbered list**, **Link**, **Table**, **Divider
line** and **Collapsible section**. The colour buttons colour the selection, or start a colour at the
cursor. The palette button (**Your colours**) adds, renames and removes your own colours, which appear after
PoB's and are kept for every build. Tab indents a line or list item (Shift+Tab outdents); press Esc and then
Tab to move out of the text box.
The view shows basic markdown: `#` headings, `-`, `*` or `1.` list items (indent two spaces to
nest), tables with a `|---|` row under the header, `**bold**`, `` `code` ``, code fences, `---`
lines and `[text](https://…)` links. Every line break stays. External links, image links included,
open in the browser; images are not shown in the notes. With two or more headings, the reader
builds a **Contents** list. Use `# Campaign {#campaign}` to give a heading a stable ID and
`[Go to campaign](#campaign)` to jump to it. Start a collapsible section with `::: details Title`
and close it with `:::` on its own line. Refer to a footnote with `[^key]` and define it on a
separate line with `[^key]: Explanation`. The **Formatting** disclosure below the editor shows
the syntax and an example. PoB colour codes still work and carry into the markdown.

### Party

Paste a support build's code or link and **Import** what it gives (auras, curses, warcries, link
skills, party member stats, enemy conditions), with **Clear**, **Disable effects** and **Rebuild
all**.

**What you give your party**, at the top, lists the open build's own auras, curses, warcries and link
skills with each one's effect on party members (for example Anger 298%) and the values they get at
that effect. This is where an aurabot checks aura effect on allies. Click an aura's or link's effect
to see where it comes from: each increased and more source (supports such as Generosity, passives,
items), with its value.

### Tools

Sub-tabs **Optimize** and **Regex**, then one for each plugin that is on (Settings > Plugins),
such as **Atlas**. The tab remembers the last one used, and Search has an entry for each. Without a
build, Tools still opens when a plugin that needs no build is on: Optimize and Regex stay greyed
out until a build loads.

**Regex** builds in-game search regexes. The strip at its top picks the page: **Items**, **Maps** in
PoE1 or **Waystones** in PoE2, **Vendor** and **Inscribed Ultimatum**, in PoE1 also **Heist**, **Gems**, **Divination Cards**, **Bestiary**,
**Tattoos** and **Runegrafts**, and in PoE2 also **Tablet** and **Relics**. The name field on the right of
that strip renames the saved regex you are editing. On every page except Items, a language select in that strip
sets the game client's language: the search text matches item text only in that language, so it must match the
language the game runs in. It starts on the app's language when the game has it, else English; Turkish is PoE2
only. A saved regex keeps its language, and opening one switches the select to it. Items always builds English
text.

**Items** builds the same in-game search regex as Items' **Create regex…** for any item type and
base, without an item in a slot. Picks stay with their item type when the type changes, so one regex can
cover several types, such as movement speed on boots and melee skill levels on daggers for levelling.
The chips under the regex list every pick: with picks on another type each chip shows its type (click the
type to open it again), and × removes the pick from any type. With picks from more than one type the regex
matches an item that has any one of them, so the match mode is Any and the base and class filters are off.
**Maps** (PoE1) and **Waystones** (PoE2) build a stash or map device search from the game's own map
modifiers, split into prefixes and suffixes. Each modifier has **+** to want it and **−** to avoid it;
clicking its text avoids it, and the short text on the right is what the regex searches for. Any avoided
modifier hides a map. **Wanted** picks whether a map needs all wanted modifiers or any one. **At least**
takes a minimum for each property line, such as Item Rarity or Pack Size, matched all or any; **Round to
tens** rounds those minimums down for a shorter regex. **Rarity**, **Tier** (from and to), **Revives**
(Waystones), **Corrupted** and **Unidentified** (Maps) narrow it further, and the last field adds your own
search text. **Test item** checks the regex against a pasted map.
**Vendor** highlights items in a vendor window. It lists the stats players shop for, such as life,
resistances, movement speed, damage and skill or gem levels; **+** or a click on the text wants a stat, and
the **Min** field next to it sets the lowest value. **Wanted** picks whether an item needs all wanted stats
or any one. **Sockets** (at least that many) and **Quality** are wanted picks too. In PoE1, **Links**
finds a linked group: pick its size and the least number of R, G and B sockets in it, then **Add** (shown
as R-G-*, where * is any colour); each added group is one more wanted pick. **Rarity** and **Item class**
narrow the search, PoE2 adds **Item level** and **Required level** spans, and the last field adds your own
search text. **Affix names** finds magic items by the affix names in their item name (such as Runner's for
10% movement speed) wherever that gives a shorter term than the stat text. Rare items never match these
names, so a search for rare items only keeps the stat text. With it on, the item level maximum (in PoE1 an
**Item level** field that appears next to it) leaves out the affix tiers that cannot roll at that level,
which keeps levelling searches short. A stat keeps its text when one of its tiers has no name that is safe
to search for.
**Tablet** and **Relics** (PoE2) find precursor tablets and Trial of the Sekhemas relics in a stash. **Type**
picks the tablet or relic types to keep, and the modifier lists show only what those types can roll, grouped
under the types that roll them. Each modifier has **+** to want it and **−** to avoid it, a click on its text
wants it, and **Min** sets the lowest value for a modifier with a range. **Wanted** picks all or any, and
**Round to tens** shortens the minimums. Tablets add **Rarity** and **Uses left** (at least that many). The
last field adds your own search text.
**Inscribed Ultimatum** in PoE1 finds Trialmaster trials. **Modifiers to avoid** lists each modifier with its
tiers: **−** or a click on the name avoids every tier, and the tier buttons avoid one tier. **Reward** wants doubled
currency, doubled divination cards, a mirrored copy or a unique item, and **Sacrifice** keeps doubled currency for the
picked currencies only; a picked currency with several amounts shows them (such as ×1, ×4 and ×8 for Divine Orb),
and picking amounts keeps only those. **Challenge** buttons cycle: one click looks for that challenge, a second skips
it (shown with **!**), a third clears it; the search uses whichever of the two forms is shorter. **Area level** and your
own search text narrow it further.
**Heist** (PoE1) finds contracts and blueprints. **Jobs** takes a Min and Max level for each job; an item matches
when it needs any of those jobs inside its span. The **Rogues** buttons fill in a rogue's job levels, and **+1 from
gear** counts every maximum one higher. **Target value** keeps contracts whose target has one of the picked values,
and **Jobs and value** picks whether an item needs both or either. **Type**, **Area level** and your own search text
narrow it further.
**Gems** (PoE1) finds skill and support gems by name: **+** or a click on a name picks it, and a gem matches any
picked name. A base skill also finds its Vaal gem, which shows the base name too. **Type** narrows the list to
skills, supports, awakened, transfigured or Vaal gems. **Gem level** takes a span, which also matches the character
level a gem requires because the game writes both the same way; **Max level** finds fully levelled gems exactly.
**Quality** takes a span, where a gem without quality counts as 0. The last field adds your own search text.
**Divination Cards**, **Bestiary**, **Tattoos** and **Runegrafts** (PoE1) pick items by name for a stash tab or the
Bestiary panel: **+** or a click on a name picks it, and **Pick all shown** adds every item the list shows. Each row
shows the card's reward, the beast's genus or the tattoo's stats, and the search box looks in those too. **Type**
narrows cards by reward and beasts to red or Harvest beasts; **Family**, **Group** and **Genus** narrow beasts, and
**Group** and **Replaces** narrow tattoos. A name marked * also matches other items: a card whose reward is another
card, or a name a rare item or rare monster can carry too; its tooltip says which. When the picks do not fit in one
search, the page splits them into parts with arrows to step through; **Save** keeps the part on screen. Rows show
the poe.ninja price in chaos, or in divines once an item is worth one or more. pobredux.com copies the prices from
poe.ninja every hour for each league. **League** picks the league, **Worth at least** hides items cheaper than that
many chaos (then **Pick all shown** picks every item at or above it), and **Sort by price** puts the most valuable
first. The line beside them says when the prices were last checked; offline, the page shows the last prices it read.
**Inscribed Ultimatum** in PoE2 finds Trial of Chaos items: an **Area level** span, the number of **Trials** (4, 7
or 10, each from a higher area level), and on 10-trial ones the **Fate** the Trialmaster drops (Cowardly, Deadly
or Victorious). The last field adds your own search text.

The list on the left holds the saved regexes of the open page, kept for every build and
separately for each game: click one to edit it (rename it in the field above), **Copy**
puts its regex on the clipboard, and the bin deletes it after a confirmation. **New regex** starts a
blank one, and **Save** names it and adds it to the list. Saved regexes also show on Overview's **Saved
regex** panel.

**Optimize**:

- **Review**: findings ranked high, medium and low, each with a suggested fix, plus key facts. **Ignore**
  works here as in Overview's Build health, and the counts leave ignored findings out.
- The right pane is split into **Gear**, **Skills** and **Tree** tabs.
- **Gear**: pick Aim (Balanced, Defence, Damage, or custom DPS / Pool / EHP weights), DPS stat (Combined, Full DPS, Avg hit, DoT), Item level, Rolls, resistance and chaos targets, defence bias, rules (keep move speed, protect EHP, keep attributes, Keep Spirit in PoE2, Cap suppression in PoE1, replace uniques), optional mod filters, and the slots (including empty slots), then **Optimize {n} slots**. **Mod filters** takes mod names separated by commas, in plain words or as written on the trade site ("cast speed", "+#% total to Cold Resistance"): **Prefer mods** favours them and can accept a slightly weaker item to get them, **Block mods** leaves them out, and the result names any filter that matched no mod. Each proposed item has **Apply** and **Trade** (Buy similar), which searches for the mods on that item; **Apply all** applies every proposal.
- **Skills**: choose active skill groups, click any support to lock it, pick Target, Supports pool (All, Normal, Lineage in PoE2 / Exceptional in PoE1), Levels, gain/cost limits and rules, then **Optimize {n} skills**. Each swap shows PoB's top alternatives to switch between, exact stat and cost deltas, **Apply**, and **Apply all**.
- When the Decision Model is enabled and ready in Settings, both **Gear** and **Skills** offer an opt-in **Review picks with Decision Model** pass that flags practical caveats and trade-offs on PoB's verified candidates.
- **Tree**: pick a stat, **Scan** for the best nodes to add and the weakest allocated ones, or **Plan** a number of points and **Allocate all**. In PoE1, **Cluster jewels** sits below the passive tree (**Find cluster jewels**, then **Apply**).
- Gains in Life, Energy Shield, EHP, Armour, Evasion and DPS also show as a percentage: the gear table's **%** column and each proposal's chips, the tree plan total and each pick, scanned nodes (per point) and cluster jewel chips. A gear proposal's percentage is measured against the build with the earlier proposals applied; a plan pick's against the build after the earlier picks.
- Results stay while the user visits other tabs and clear when another build opens.

### Compare

"Compare with" another build (**Add build…** takes a code, link or saved build), then the Summary,
Tree, Items, Skills and Config panes with **Only differences**. The Tree pane can copy their tree
into this build, and the Config pane their config into this build's active config set; the Items pane has **Buy similar** and **Use theirs** per slot, and hovering a
jewel socket row shows where that socket sits on your tree.
The assistant and MCP clients have the same comparison: `compare_build` reads the differences without changing
either build, and `copy_config` copies the other build's config. Both take a code, link or saved build, or use the
build open in the Compare tab.

### Atlas

A Tools sub-tab added by the Atlas planner plugin (Settings > Plugins); it opens without a build and plans the
atlas passive tree of the open game. Click a passive to take the path to it, and click a taken one
to refund it. PoE1 allows 150 points. Hold Alt over a passive with options to pick one on the
tree; the side panel's **Choices** list does the same. The bar holds the plan list (its menu has
**New plan**, **Rename** and **Delete plan**), search (Ctrl+F, Enter jumps to the next match), a dropdown that
shows, fades or hides unallocated passives (U; search matches and highlights stay visible), Fit (F), Undo and Redo
(Ctrl+Z, Ctrl+Y), **Optimize** (keeps the plan's notables, keystones, wormholes, end passives and locked passives and finds a route
to them with fewer points; Undo puts the old route back), **Reset**, and the share code menu (**Copy share code**,
**Open a share code**). Shift+click a passive to lock it, so Optimize keeps it: a locked passive has a white
ring, and Shift+click again unlocks it. After a search, the lock icon beside the count locks every match in the plan, such
as all explicit modifier passives. Locks save with the plan; share codes leave them out. Pasting a share code anywhere on the tab opens it. In PoE1, click a mastery (the icon at the
centre of a cluster) to highlight every cluster of that content, such as all Shrines clusters; click it again or
press Esc to clear it. In PoE2 the side panel
has a **Timeline** to step through the plan and add named milestones. Plans save as you go.

### Phone

A Tools sub-tab added by the Phone companion plugin (Settings > Plugins); it opens without a build.
**Start** shows a QR code and an address on the local network; a phone on the same Wi-Fi that scans it
sees the open build in five tabs along the bottom: Overview (pickers for the main skill, the minion and
the enemy, then damage, pools, resistances, and sheets for all stats, defences and build health), Tree (the passive tree: drag to pan, pinch or
double-tap to zoom, search, tap a node or jewel socket for its stats), Gear (equipped items by weapon
set; tap one for its tooltip), Skills (socket groups; tap a gem for its tooltip) and Config (the
options set away from their defaults). It updates as the build changes. The phone can change only what
the build is calculated for, as the sidebar does: the main skill (with its active skill, stat set, part
and trigger source), the minion (with its skill and item set) and the enemy (type, boss and resistance
penalty). The desktop shows each change at once. The phone cannot edit gear, gems
or the tree, open files or start trade searches. The connection is plain HTTP, so
the phone's browser blocks copying the build code. **Stop**, switching the plugin off, closing the app
or 30 minutes without use ends it, and the old code stops working. If Windows marks the network as
Public, the tab warns before anyone scans. While it runs, the tab shows the code beside the address
(with a copy button) and the number of phones connected; **Hide code** and **Show code** toggle the code.

Scanning the code also pairs the phone. A paired phone can add the page to its home screen and open it
later without the code, but only while the server is running. The server keeps the same port between
starts; if the PC gets a new network address, the tab warns that paired phones must scan again. The
tab lists paired phones with the date each was last used. **Forget** removes one and **Forget all**
removes every one, and a forgotten phone must scan the code again.

## Settings (Ctrl+,)

Settings fills the window: the stats sidebar and the assistant panel are hidden while it is open, and Ctrl+B does
nothing until it closes.

- **General**: language, **Saving** ("Auto-save", off by default: saves the open build to its file every 1, 2, 5, 10, 15 or 30
  minutes when it has changes; a build without a file needs Save once first, and a file that another program
  changed is left alone with a message until the user saves it), **Startup** ("Start with an empty build": off reopens the last build; on
  starts empty, and the Builds page still offers the last build under Unsaved session; "Keep running in
  the tray": closing the window leaves the app in the system tray with the MCP server still on, the tray
  icon opens it again or quits it, and starting the app again brings it back from the tray; "Start when
  you sign in": opens the app at sign-in, in the tray when that option is on), **Graphics**
  (Linux only: "Draw the window on the GPU", Automatic, On, "On, copied frames" or Off; Automatic keeps
  it on and adjusts it for NVIDIA's driver ("On, copied frames" outside Wayland), and turns it off only in
  the AppImage on AMD and Intel, where the window can stay black; "Paint pages on the CPU"; "Fixed 60 fps frame timing"; and, on a
  Wayland desktop, "Run through XWayland"; these are things to try one at a time when the app or the
  tree is slow, with the tree speed test to compare; a change applies after a restart, and the group
  offers **Restart**, as does a toast at the bottom right once you leave that page; the next start
  asks "Keep these graphics settings?" and switches back by itself after 20 seconds without an
  answer, so a black window recovers; on a machine where an older version kept the window off the GPU,
  the first start with Automatic asks "Keep drawing on the GPU?" the same way, and switching back sets
  Off), and **Links
  and trade** (on Windows, "Open PoE1 build links (pob://)" and "Open PoE2 build links (pob2://)"
  choose whether those links open in PoB Redux; each row says which app opens them now, and turning
  one off gives the links back to the previous app or Path of Building; plus "Open trade searches in
  the app"), and **Settings file**: **Export settings** saves one .json file with six groups: layouts
  (custom layout pages for both games, whether the custom layout is on, hidden tabs, sidebar side and
  the tree toolbar position), appearance (theme, contrast, scale, font, cursor, tab icons, note colours),
  panels (section order and open sections in Overview, Calcs, Config, Items, Builds and the sidebar),
  build settings (tree options, number format, defaults, trade stat weights), hotkeys and overlays, and
  saved regex (with the page language, price filters and price league). It leaves out sign-ins, the MCP token, assistant chats, characters, recent builds, folder
  paths and window positions. **Import settings** opens such a file, lists the groups it holds with a
  tick box each, and **Import and reload** replaces only the ticked groups: a setting the file does not
  hold goes back to its default. The window then reloads and the open build stays open. A custom font
  file is not in the file: the import names the font, to add again under Appearance.
- **Appearance**: theme (System, Dark, Light, Wraeclast, Abyss, Breach, Ritual, Delirium, Ezomyr,
  Harvest, Wildwood, Kingsmarch), cursor, contrast, **Font** (Figtree, the default; the system font;
  or a custom font: choose a .ttf, .otf, .woff or .woff2 file under **Font file**, and **Remove**
  goes back to Figtree; numbers always stay in Figtree), interface scale (Ctrl+= and Ctrl+- change it,
  Ctrl+0 resets it), "Always show tabs as icons", **Tabs** (which tabs the bar shows; **Pages** while
  the custom layout is on), and **Custom layout** (pages of views side by side, with **Reset pages**,
  then **Snap dividers** while it is on; see Custom layout under Tabs).
- **Build and tree**: **Passive tree** (in PoE2 "Ascendancy in the tree center", and "Draw the
  passive tree on the GPU", on by default and greyed out when unsupported), **Number format**
  (thousands and decimal separators), **Defaults** (default gem quality, default level for new
  builds, default affix roll), and **Engine** ("New calculation engine", on by default: a faster
  engine calculates most numbers beside Path of Building; off, Path of Building calculates all of
  them. Turn it off if a number looks wrong. The change applies at once and the open build stays open).
- **Audio**: **Speech input** (voice input on this computer with a choice of Whisper speech models
  and, for multilingual models, the language you speak), **Wake word** ("Hey Redux" with **Your
  voice**, a two-minute setup: say it eight times, read a paragraph, say it three more), and **Read
  aloud** (**Read answers aloud** and a **Speech engine**: **Phonon (English)**, a downloadable
  English voice with a voice picker; **VoxCPM2 (30 languages)**, Turkish included, downloaded with
  one click (llama.cpp's server and the model, about 3.6 GB, with the size formatted for the interface
  language) and run on this computer: the app starts
  it when an answer is read and stops it after 5 idle minutes, and it takes about 8 GB of graphics
  memory while running; or **Speech server**, a text-to-speech server the user runs, such as VoxCPM2
  with vLLM-Omni or llama.cpp-omni. VoxCPM2 and a speech server take an optional voice sample WAV so
  every answer uses that voice (without one, VoxCPM2 uses a voice made once from a description); a
  speech server also has an address, a model name and the sample's transcript, and answers are sent
  to that address. Each engine has a test button).
  **Speaking speed** (0.85× to 1.75×) reads faster or slower with every engine, keeping the pitch.
- **Hotkeys**: configure global overlay hotkeys (toggle click-through, show/hide Gear overlay, and
  show/hide Skills overlay), the passive tree attribute keys (two single keys each for Strength,
  Dexterity and Intelligence; keys the tree already uses are refused), and view a reference of in-app
  keyboard shortcuts.
- **Assistant**: choose and set up the provider (Claude Code, Codex, GitHub Copilot, Cursor, Grok,
  Kimi Code, OpenCode, Antigravity, Ollama on this computer, llama.cpp on this computer (a running
  llama-server, at http://localhost:8080/v1 unless the Address is changed), OpenRouter (using an
  OpenRouter API key, shared with Experimental if already saved), or OpenAI-compatible for a
  server such as LiteLLM, llama-swap or LM Studio), sign in, pick models, "Ask before each change",
  and **Allowed folders** (local folders the assistant is allowed to read, such as your own build
  files, notes or build corpus; read-only).
  Each provider has an on/off switch; the app never starts a provider that is off and shows it as Off.
  Ollama, llama.cpp, OpenRouter and OpenAI-compatible have an Address and an API key (required for
  OpenRouter, optional for the others); OpenAI-compatible needs an Address
  (the base URL, usually ending in /v1) before it lists models. An http:// address only works for this
  computer or the local network; any other server needs https://, here and in Experimental. Claude Code or Codex signed in with an
  API key shows a warning, since its use is then billed as API credit rather than the user's Claude or
  ChatGPT plan; **Sign in with your plan** opens a terminal to sign in with the plan instead. Claude
  Code uses an `ANTHROPIC_API_KEY` in its environment even after a plan sign-in, so then the warning says
  to unset it and restart the app. Ollama on this computer loads the chosen model ahead of the first
  question and keeps it for 30 minutes; picking another provider or model lets it go again. llama.cpp
  reads the prompt ahead of the first question too; the server keeps its own models loaded.
- **MCP server**: "Enable MCP server" and the port, with the address, token and ready-made commands
  for connecting a client. "Ask before a tool discards work" (on by default) makes tools that replace
  the open build or delete part of it ask first; a client may still ask on its own. To keep the server
  up without the window, turn on "Keep running in the tray" under General.
- **Plugins**: optional features, each off until switched on. Switching one on downloads its files
  for the open game and adds its sub-tabs to Tools, such as Atlas for the Atlas planner; switching it
  off removes those files and sub-tabs but keeps the plans or other work it saved.
- **Experimental**: decision models (TypeSafe Jev, Cloudflare Clef, OpenRouter, Kev on your own GPU, or a chat
  model on any OpenAI-compatible server such as llama.cpp, Ollama or vLLM).
- **About**: **Updates** (version, **Check for updates**, then Update and Restart; the app also
  checks once shortly after start) and **Diagnostics** (engine state and boot time, scoring workers,
  the PoB version and commit, the MCP address when the server is on, the last engine call, the build
  revision, the log folder and **Save report…** for bug reports).

## The assistant panel

Opened with the status bar icon, Ctrl+L or Search. It sits on the side opposite the stats sidebar, on the
right by default; drag its header to the other side to swap the two, drag its inner edge to resize,
or **Pop out** to its own window. It runs on the user's own plan with the provider chosen in
Settings, Assistant. A thread sidebar runs down the panel's left edge: a new-thread button and one
coloured icon per thread, two letters from its title. The sidebar button at its top shows the thread titles
with search, pin, rename and delete. In a wide panel or window the titles stay beside the chat; in a
narrow one they open over it. Right-click a thread for Pin, Rename and Delete. Ctrl+N starts a
thread, Ctrl+Shift+[ and ] switch threads. Each reply is headed by the model that wrote it. The
composer has the model picker, reasoning effort, speed, and **Auto** or **Supervised**
for changes; Supervised asks before each change. Every web lookup asks first. After a reply that
changed the build, a bar shows the stat changes with **Keep** and **Undo**. The assistant can start a new
build with a class and ascendancy while another is open; it asks first only if that build has unsaved
changes, and Undo brings it back. Enter sends,
Shift+Enter adds a line, "/" lists the tools. Typing "@" and part of a name lists matching uniques, skill and support
gems, keystones and notables; picking one tags it in the message ("@Kaom's Heart"). The paperclip button attaches
images and text files (build files, loot filters, notes), up to 8 per message; pasting a screenshot or dropping files on
the panel does the same. Attached files go to the chosen provider with the message, stay with the thread and are deleted
with it; if the model cannot read images, the composer says so. A message written while a reply is running waits as
**Next** above the box and is sent when the reply ends; click it to edit it. If the reply is stopped or fails, waiting
messages go back into the box. With voice input on, the microphone button records;
while it listens the box shows a live waveform, a timer and **Cancel** (Esc). With the wake word on,
"Hey Redux" and a question sends it hands-free, even with the game focused (when it wakes on other
speech, nothing is sent; a non-empty transcript with no wake token anywhere is learned as not the
wake word when the profile has setup samples, so it wakes on it less often); the status bar shows an
ear while it listens. Spoken questions get a short answer, read aloud when **Read answers aloud**
is on, and each reply has a read-aloud button once the chosen speech engine is ready: the Phonon
voice or VoxCPM2 is downloaded, or a speech server address is set. If reading aloud fails, the reason shows under the
conversation until it is closed or the next answer is read.

## Trade

- **Trader** on the Items tab searches upgrades for every slot, weighted by the build. Live prices
  and whispers need **Sign in with Path of Exile** with trade permission; without it the Trader
  still builds the search links. That sign-in is separate from the trade website's own: Redux
  searches and lists items with it, but **Open on trade site** and **Open listing** open the website,
  which asks for its own sign-in.
- Signed in, **Find** searches one slot and lists the results in the Trader. **Link** on a row shows
  its trade link, with **Price** (list and weigh the link in the box), **Copy** and **Open on trade
  site**. The trade site limits how large a search may be. When it refuses one, the Trader repeats it
  with only the most useful weighted stats and says how many it used. If even the smallest search is
  refused, the row says so: remove required or blocked stats under **Stats**. **Sign in again** shows
  when the site says a sign-in raises the limit.
- **Weight set** loads a set of stat weights: the starter sets Damage, Defence and Balanced, or
  one saved with **Save as**. **Delete** removes a saved set. Saved sets are kept per game. The
  **Weigh by** box lists the weights two per row; each shows the build's current value of that stat
  under **Now**, and after **Import** the value before and after. **Add stat** is the last cell of
  the box. Clicking the **Weigh by** or **Slots** header collapses that box to one line, and the
  Trader remembers it. **Find all slots** opens the slot list again.
- Each slot lists its top three listings with price, score and the change in every weighted
  stat; **Show N more** lists the rest. Clicking a slot name with results (or **Hide listings**)
  collapses its listings without losing them, and closing **Trader** keeps the pulled listings for
  the open build so reopening re-scores them locally without hitting the trade API again. Clicking a
  listing's stat changes opens how each weight adds up to the score. Clicking the name picks the
  listing for the total. **Import** and **Whisper** (or **Open listing**) act on that listing.
  **Open listing** searches the trade site for that seller, base type, item level and exact price. A
  second item from the seller that matches all of them shows too.
- The assistant can read those pulled listings, scored against the build as it is now, but it
  never starts a trade search. To have it compare listings, run the search in the Trader first.
  It does not see seller names.
- Hovering a jewel socket row, or a special jewel row, shows where its socket sits on the tree.
- **Buy similar** (Items, Compare, item windows, and **Trade** on Optimize proposals) opens a
  dialog with league, listing status (Instant Buyout at first) and the item's mods to tick. Signed in,
  **Search** lists the matches in the dialog, each weighed against the build, with **Import** and
  **Whisper** or **Open listing**; **Edit search** goes back to the choices. **Open on trade site**
  opens the same search on the website and copies its link. From an Optimize proposal it starts on
  **Weighted by build**: a weighted-sum search with the aim's DPS, Life and Effective HP weights, the
  listing status and an optional max price; **Exact mods** is the tick-list search.
- Searches open in the browser, or in an app window when Settings, General, "Open trade searches in
  the app" is on. PoE2 searches open on pathofexile2.com/trade and PoE1 searches on
  pathofexile.com/trade. The site lists a weighted search cheapest first; click the sum on a result to
  sort by it.

## Not in the app

- Dropping a build file onto the window does nothing. Open files with **Open file…**, or open an
  .xml with PoB Redux from the file manager.
- On Windows and macOS the window always draws on the GPU; only Linux has the GPU setting.
  `POB_REDUX_GPU=1` or `WEBKIT_DISABLE_DMABUF_RENDERER` in the environment overrides it.
