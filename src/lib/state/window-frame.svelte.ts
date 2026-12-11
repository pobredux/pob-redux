import { getCurrentWindow } from "@tauri-apps/api/window";
import { isMac } from "$lib/keys";

class WindowFrame {
  maximized = $state(false);
  fullscreen = $state(false);

  /** macOS draws its traffic lights over the left end of our title bar, except in full screen. */
  get lights() {
    return isMac && !this.fullscreen;
  }

  constructor() {
    const win = getCurrentWindow();
    const read = async () => {
      this.maximized = await win.isMaximized().catch(() => false);
      if (isMac) this.fullscreen = await win.isFullscreen().catch(() => false);
    };
    void read();
    void win.onResized(read);
  }
}

export const windowFrame = new WindowFrame();
