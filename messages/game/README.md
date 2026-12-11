# Game Data Locale Overrides

Base game translations (items, gems, passives, keywords, and stat templates) are exported from Path of Exile's official CDN and downloaded on demand from R2 (see `locales/poe1.json` and `locales/poe2.json`).

Use this folder to submit pull requests that:
- Fix a specific game translation without editing generated files.
- Provide community game-data translations for languages not in GGG's international CDN (such as `tr` in PoE1, or Simplified Chinese proper nouns in `zh-CN`). PoE2 ships Turkish since 1.0, so `tr` there comes from the game, with English for the lines GGG has not translated yet.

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
  "descriptions": { "Fires a bolt of lightning...": "..." },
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

## Notes
- Every key is optional. Missing keys fall back to the R2 pack if one exists, or to English otherwise.
- `descriptions` covers gem descriptions and unique item flavour text (full text or individual lines).
- `clientLabels` also powers item/gem tooltip property headers and acts as a fallback when a PoB label is missing from `messages/pob/<locale>.json`.
- Keep PoB's internal engine English: never translate mod strings inside Lua or XML exports. The frontend translates for display and reverses localized Ctrl+C item pastes back to English automatically.
