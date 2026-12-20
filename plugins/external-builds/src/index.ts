import { definePlugin, m } from "$lib/plugin-api";

export default definePlugin({
  id: "external-builds",
  name: () => m.external_builds_name(),
  description: () => m.external_builds_description(),
  author: "Tunahan Yeniyayla",
  games: ["poe1", "poe2"],
  communitySources: [
    { id: "discover", label: () => m.external_builds_discover(), component: () => import("./Discover.svelte") },
  ],
});
