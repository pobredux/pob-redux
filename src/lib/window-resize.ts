import { getCurrentWindow } from "@tauri-apps/api/window";

type ResizeDirection = Parameters<ReturnType<typeof getCurrentWindow>["startResizeDragging"]>[0];

const HANDLES: { dir: ResizeDirection; style: string }[] = [
  { dir: "North", style: "top:0;left:8px;right:8px;height:4px;cursor:n-resize" },
  { dir: "South", style: "bottom:0;left:8px;right:8px;height:4px;cursor:s-resize" },
  { dir: "East", style: "top:8px;right:0;bottom:8px;width:4px;cursor:e-resize" },
  { dir: "West", style: "top:8px;left:0;bottom:8px;width:4px;cursor:w-resize" },
  { dir: "NorthWest", style: "top:0;left:0;width:8px;height:8px;cursor:nw-resize" },
  { dir: "NorthEast", style: "top:0;right:0;width:8px;height:8px;cursor:ne-resize" },
  { dir: "SouthWest", style: "bottom:0;left:0;width:8px;height:8px;cursor:sw-resize" },
  { dir: "SouthEast", style: "bottom:0;right:0;width:8px;height:8px;cursor:se-resize" },
];

export function installWindowResizeHandles() {
  if (typeof navigator === "undefined" || !/Linux/i.test(navigator.userAgent)) return;
  const win = getCurrentWindow();
  const root = document.createElement("div");
  root.setAttribute("aria-hidden", "true");
  root.style.cssText = "position:fixed;inset:0;pointer-events:none;z-index:99999";

  for (const { dir, style } of HANDLES) {
    const el = document.createElement("div");
    el.style.cssText = `position:fixed;pointer-events:auto;${style}`;
    el.addEventListener("pointerdown", (e) => {
      if (e.button !== 0) return;
      e.preventDefault();
      void win.startResizeDragging(dir).catch(() => {});
    });
    root.appendChild(el);
  }
  document.body.appendChild(root);

  const sync = () => {
    void win
      .isMaximized()
      .then((max) => {
        root.style.display = max ? "none" : "";
      })
      .catch(() => {});
  };
  sync();
  void win.onResized(sync).catch(() => {});
}
