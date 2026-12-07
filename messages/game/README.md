# Game Data Locale Overrides

Base game translations (items, gems, passives, keywords, and stat templates) are exported from Path of Exile's official CDN and downloaded on demand from R2 (see `locales/poe1.json` and `locales/poe2.json`).

Use this folder to submit pull requests that:
- Fix a specific game translation without editing generated files.
- Provide community game-data translations for languages not in GGG's international CDN (such as `tr` or Simplified Chinese proper nouns in `zh-CN`).

## File Layout

Create a plain JSON file at:
- `messages/game/poe2/<locale>.json`
- `messages/game/poe1/<locale>.json`

The app loads matching files automatically and merges them on top of the R2 pack. If no R2 pack exists for `<locale>`, the override file works standalone.

## Supported Keys (all optional)

```json
{
  "classes": { "Witch": "..." },
  "itemClasses": { "Belts": "..." },
  "bases": { "Heavy Belt": "..." },
  "uniques": { "Headhunter": "..." },
  "gems": { "Fireball": "..." },
  "gemTags": { "Fire": "..." },
  "passives": { "Chaos Inoculation": "..." },
  "passiveFlavours": { "...": "..." },
  "keywords": {
    "Ignite": { "term": "...", "definition": "..." }
  },
  "clientLabels": {
    "Item Class": "...",
    "Rarity": "...",
    "Unique": "...",
    "Corrupted": "..."
  },
  "statExact": { "Cannot be Frozen": "..." },
  "statTemplates": { "+{0} to maximum Life": "+{0} ..." }
}
```
