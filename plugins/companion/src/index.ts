import { definePlugin, m, type PluginData } from "$lib/plugin-api";
import data from "../data.json";

export default definePlugin({
  id: "companion",
  name: () => m.companion_name(),
  description: () => m.companion_description(),
  author: "PoB Redux",
  games: ["poe1", "poe2"],
  data: data as PluginData,
  views: [
    {
      id: "phone",
      label: () => m.companion_view(),
      name: "Phone",
      icon: "device-mobile",
      minWidth: 360,
      needsBuild: false,
      component: () => import("./CompanionView.svelte"),
    },
  ],
});
