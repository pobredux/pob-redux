import { definePlugin, m } from "$lib/plugin-api";

export default definePlugin({
  id: "stash",
  name: () => m.stash_name(),
  description: () => m.stash_description(),
  author: "Joop",
  games: ["poe1", "poe2"],
  views: [
    {
      id: "stash",
      label: () => m.stash_view(),
      name: "Currency",
      icon: "folder",
      minWidth: 740,
      needsBuild: false,
      component: () => import("./StashView.svelte"),
    },
  ],
});
