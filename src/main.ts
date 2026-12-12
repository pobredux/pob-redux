// First import: it overwrites Paraglide's getLocale() before any component module loads.
import "$lib/state/locale.svelte";
import "$lib/plugin-loader";
import "./app.css";
import { mount } from "svelte";
import { invoke } from "@tauri-apps/api/core";
import App from "./App.svelte";
import AssistantWindow from "./AssistantWindow.svelte";
import ItemWindow from "./ItemWindow.svelte";
import OverlayWindow from "./OverlayWindow.svelte";
import TabWindow from "./TabWindow.svelte";
import { IS_ASSISTANT_WINDOW, IS_ITEM_WINDOW, OVERLAY_KIND, TAB_PAGE, TAB_SIDEBAR, TAB_VIEW } from "$lib/window";
import { isLinux } from "$lib/keys";

// The Linux runtime moves windows from the page's app-region boxes, because Chromium keeps the press from the window manager.
if (isLinux) document.documentElement.dataset.nativeDrag = "";

const logError = (message: string) => void invoke("log_frontend", { level: "error", message }).catch(() => {});
let observerLoops = 0;
window.addEventListener("error", (e) => {
  // One is a harmless deferred resize; dozens a second mean a layout flipping every frame.
  if (e.message.startsWith("ResizeObserver loop")) {
    if (++observerLoops === 30) logError("ResizeObserver loop: 30 warnings within 1 s, a layout is flipping every frame");
    setTimeout(() => observerLoops--, 1000);
    return;
  }
  logError(`${e.message} (${e.filename}:${e.lineno}:${e.colno})`);
});
// A bare Alt release puts the frameless window in system-menu mode, which holds the mouse until the next click.
window.addEventListener("keyup", (e) => {
  if (e.key === "Alt") e.preventDefault();
});
window.addEventListener("unhandledrejection", (e) => {
  const r = e.reason;
  logError(`unhandled rejection: ${r instanceof Error ? (r.stack ?? r.message) : String(r)}`);
});

const app = mount(IS_ASSISTANT_WINDOW ? AssistantWindow : IS_ITEM_WINDOW ? ItemWindow : OVERLAY_KIND ? OverlayWindow : TAB_VIEW || TAB_PAGE || TAB_SIDEBAR ? TabWindow : App, { target: document.getElementById("app")! });

export default app;
