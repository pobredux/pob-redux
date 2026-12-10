import { getCurrentWindow } from "@tauri-apps/api/window";
import type { ViewId } from "$lib/state/build.svelte";

export const WINDOW_LABEL = getCurrentWindow().label;

export const IS_MAIN_WINDOW = WINDOW_LABEL === "main";

/** This webview is the assistant popped out of the main window (`assistant.rs`). */
export const IS_ASSISTANT_WINDOW = WINDOW_LABEL === "assistant";

/** This webview is an item popped out of the Items view (`item_window.rs`). */
export const IS_ITEM_WINDOW = WINDOW_LABEL === "item";

const TORN = WINDOW_LABEL.startsWith("tab-") ? WINDOW_LABEL.slice(4) : null;

/** The custom layout page this webview holds when the page is torn off the main window. */
export const TAB_PAGE = TORN?.startsWith("page-") ? TORN.slice(5) : null;

/** This webview is the sidebar opened in its own window. */
export const TAB_SIDEBAR = TORN === "sidebar";

/** The tab this webview holds when it is a tab torn off the main window (`tab_window.rs`). */
export const TAB_VIEW = TORN && !TAB_PAGE && !TAB_SIDEBAR ? (TORN as ViewId) : null;

export type OverlayKind = "gear" | "skills";

export const OVERLAY_KIND: OverlayKind | null =
  WINDOW_LABEL === "overlay-gear" ? "gear" : WINDOW_LABEL === "overlay-skills" ? "skills" : null;
