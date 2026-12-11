import type { Game } from "$lib/plugin-api";

export type NodeKind = "normal" | "notable" | "keystone" | "wormhole" | "mastery" | "start";

export interface AtlasNode {
  id: number;
  name: string;
  stats: string[];
  x: number;
  y: number;
  kind: NodeKind;
  icon: string | null;
  group: number;
  links: number[];
  choices?: { id: number; stats: string[] }[];
  reminder?: string[];
  flavour?: string[];
  /** PoE2: the league subtree whose start the node hangs from. */
  subtree?: string;
}

export interface AtlasEdge {
  a: number;
  b: number;
  /** cx, cy, r, a1, a2, ccw: the connector follows this circle from a to b. */
  arc?: [number, number, number, number, number, 0 | 1];
}

/** A static picture: sprite key, centre, size in tree units, rotation in radians; `half` draws the top half and its mirror. */
export interface ArtPiece {
  s: string;
  x: number;
  y: number;
  w: number;
  h: number;
  rot?: number;
  half?: boolean;
}

export interface AtlasFile {
  game: Game;
  patch: string;
  points: number | null;
  bounds: [number, number, number, number];
  /** Sheet name -> file in the plugin's data and tree units per sheet pixel. */
  sheets: Record<string, { file: string; scale: number }>;
  /** Sprite key -> sheet, x, y, w, h in sheet pixels. */
  sprites: Record<string, [string, number, number, number, number]>;
  tile: string | null;
  under: ArtPiece[];
  over: ArtPiece[];
  /** PoE2 start nodes drawn as their league's emblem. */
  emblems: Record<number, string>;
  nodes: AtlasNode[];
  edges: AtlasEdge[];
  roots: number[];
}
