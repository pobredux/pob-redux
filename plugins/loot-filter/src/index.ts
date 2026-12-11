import { definePlugin, m } from "$lib/plugin-api";

export default definePlugin({
  id: "loot-filter",
  name: () => m.loot_filter_view(),
  description: () => m.loot_filter_description(),
  author: "Tunahan Yeniyayla",
  games: ["poe2"],
  views: [
    {
      id: "loot-filter",
      label: () => m.loot_filter_view(),
      name: "Loot filter",
      icon: "sliders-horizontal",
      minWidth: 480,
      needsBuild: false,
      component: () => import("./LootFilterView.svelte"),
    },
  ],
});
