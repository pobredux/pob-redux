import { artPath, statusArtPath, type ArtMap } from "$lib/item-art";
import { blobUrl, get } from "./api";

type Game = ArtMap["game"];
type ArtItem = Parameters<typeof artPath>[1];

const maps = new Map<Game, Promise<ArtMap | null>>();

function artMap(game: Game): Promise<ArtMap | null> {
  let map = maps.get(game);
  if (!map) {
    map = get(`/art/maps/${game}.json`)
      .then((r) => (r.ok ? (r.json() as Promise<ArtMap>) : null))
      .catch(() => null);
    maps.set(game, map);
  }
  return map;
}

function url(map: ArtMap, path: string | null | undefined): Promise<string | null> {
  const tag = path ? map.files[path] : undefined;
  return tag ? blobUrl(`/art/${map.game}/${tag}/${path}`) : Promise.resolve(null);
}

export async function itemArt(item: ArtItem, supportGem = false): Promise<string | null> {
  const map = await artMap(item.game);
  return map ? url(map, artPath(map, item, supportGem)) : null;
}

export async function skillArt(game: Game, names: string[]): Promise<string | null> {
  const map = await artMap(game);
  if (!map) return null;
  for (const name of names) {
    const path = map.skills?.[name] ?? statusArtPath(map, name) ?? artPath(map, { game, name, baseName: name, rarity: null });
    if (path) return url(map, path);
  }
  return null;
}

// The game names these Icon<attributes>_<ascendancy id>, and a class's own icon is the part before the underscore.
export async function classArt(game: Game, ids: string[], classIds: string[]): Promise<string | null> {
  const map = await artMap(game);
  const icons = map?.classIcons;
  if (!map || !icons) return null;
  const keys = Object.keys(icons);
  const keyFor = (id: string) => keys.find((k) => k.endsWith(`_${id}`));
  for (const id of ids) {
    const key = keyFor(id);
    if (key) return url(map, icons[key]);
  }
  for (const id of classIds) {
    const key = keyFor(id);
    const prefix = key?.slice(0, key.lastIndexOf("_"));
    if (prefix && icons[prefix]) return url(map, icons[prefix]);
  }
  return null;
}
