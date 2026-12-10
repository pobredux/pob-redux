import { relaunch } from "@tauri-apps/plugin-process";
import { endGpuTrial, gpuStatus, setGraphics, type GpuMode, type GpuStatus, type GraphicsOptions } from "$lib/engine.svelte";
import { build } from "$lib/state/build.svelte";
import { confirm } from "$lib/state/confirm.svelte";
import { m } from "$lib/paraglide/messages";

const TRIAL_SECONDS = 20;

/** Linux only: how WebKitGTK draws the window, which takes effect at the next start. */
class GpuStore {
  status = $state<GpuStatus | null>(null);
  needsRestart = $derived(!!this.status?.restart);
  drawsOnGpu = $derived(!!this.status && (this.status.forced ? this.status.active : this.status.mode === "auto" ? this.status.auto_on : this.status.mode !== "off"));

  async init() {
    this.status = await gpuStatus().catch(() => null);
    if (this.status?.trial) await this.confirmTrial(this.status.auto_trial);
  }

  async set(mode: GpuMode) {
    if (this.status) this.status = await setGraphics(mode, this.status.options);
  }

  async setOption(name: keyof GraphicsOptions, on: boolean) {
    if (this.status) this.status = await setGraphics(this.status.mode, { ...this.status.options, [name]: on });
  }

  async restart() {
    await build.flushAutosave();
    await relaunch();
  }

  private async confirmTrial(auto: boolean) {
    const keep = await confirm.ask({
      title: auto ? m.graphics_auto_trial_title() : m.graphics_trial_title(),
      message: auto ? m.graphics_auto_trial_body() : m.graphics_trial_body(),
      ok: m.gpu_trial_keep(),
      cancel: m.gpu_trial_revert(),
      timeout: TRIAL_SECONDS,
      countdown: (seconds) => m.gpu_trial_countdown({ seconds }),
    });
    this.status = await endGpuTrial(keep);
    if (!keep) await this.restart();
  }
}

export const gpu = new GpuStore();
