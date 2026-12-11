import type { AtlasNode } from "./types";

export type NodeState = 0 | 1 | 2;

const FRAMES: Partial<Record<AtlasNode["kind"], [string, string, string]>> = {
  normal: ["frame:PSSkillFrame", "frame:PSSkillFrameHighlighted", "frame:PSSkillFrameActive"],
  notable: ["frame:NotableFrameUnallocated", "frame:NotableFrameCanAllocate", "frame:NotableFrameAllocated"],
  keystone: ["frame:KeystoneFrameUnallocated", "frame:KeystoneFrameCanAllocate", "frame:KeystoneFrameAllocated"],
  wormhole: ["frame:WormholeFrameUnallocated", "frame:WormholeFrameCanAllocate", "frame:WormholeFrameAllocated"],
};

/** The frame for a node that is unallocated (0), can be allocated (1) or is allocated (2). */
export function frameKey(n: AtlasNode, state: NodeState): string | null {
  return FRAMES[n.kind]?.[state] ?? null;
}

export function iconKey(n: AtlasNode, active: boolean): string | null {
  const on = active ? "Active" : "Inactive";
  if (n.kind === "wormhole") return `wormhole${on}:Wormhole`;
  if (n.kind === "mastery") return n.icon ? `mastery:${n.icon}` : null;
  if (!n.icon || n.kind === "start") return null;
  return `${n.kind}${on}:${n.icon}`;
}

export function artKeys(n: AtlasNode): string[] {
  const keys = [frameKey(n, 0), frameKey(n, 1), frameKey(n, 2), iconKey(n, false), iconKey(n, true)];
  return keys.filter((k): k is string => !!k);
}
