import { openUrl, takeWebviewCrash, webviewRuntime, type WebviewCrash } from "$lib/engine.svelte";

const DISMISSED_KEY = "pob-redux:webview-old-dismissed";
const RUNTIME_PAGE = "https://developer.microsoft.com/microsoft-edge/webview2/";

class WebviewStore {
  crash = $state<WebviewCrash | null>(null);
  old = $state<string | null>(null);

  /** Set when the page was reloaded after its renderer died; the engine still holds the build. */
  async takeCrash(): Promise<WebviewCrash | null> {
    this.crash = await takeWebviewCrash().catch(() => null);
    return this.crash;
  }

  async checkRuntime() {
    const r = await webviewRuntime().catch(() => null);
    this.old = r?.old && localStorage.getItem(DISMISSED_KEY) !== r.version ? r.version : null;
  }

  dismissOld() {
    if (this.old) localStorage.setItem(DISMISSED_KEY, this.old);
    this.old = null;
  }

  getRuntime() {
    void openUrl(RUNTIME_PAGE);
  }
}

export const webview = new WebviewStore();
