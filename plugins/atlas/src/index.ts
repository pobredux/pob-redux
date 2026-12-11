import { definePlugin, m, type PluginData } from "$lib/plugin-api";
import data from "../data.json";

export default definePlugin({
  id: "atlas",
  name: () => m.atlas_name(),
  description: () => m.atlas_description(),
  author: "PoB Redux",
  games: ["poe1", "poe2"],
  data: data as PluginData,
  views: [
    {
      id: "atlas",
      label: () => m.atlas_view(),
      name: "Atlas",
      icon: "globe",
      minWidth: 760,
      needsBuild: false,
      component: () => import("./AtlasView.svelte"),
    },
  ],
});
