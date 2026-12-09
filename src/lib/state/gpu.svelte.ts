import { relaunch } from "@tauri-apps/plugin-process";
import { endGpuTrial, gpuStatus, setGpuMode, type GpuMode, type GpuStatus } from "$lib/engine.svelte";
import { build } from "$lib/state/build.svelte";
import { confirm } from "$lib/state/confirm.svelte";
import { m } from "$lib/paraglide/messages";

const TRIAL_SECONDS = 20;

const drawsOnGpu = (s: GpuStatus) => (s.mode === "auto" ? s.auto_on : s.mode === "on");

/** Linux only: whether WebKitGTK draws the window on the GPU, which takes effect at the next start. */
class GpuStore {
  status = $state<GpuStatus | null>(null);
  needsRestart = $derived(!!this.status && !this.status.forced && drawsOnGpu(this.status) !== this.status.active);

  async init() {
    this.status = await gpuStatus().catch(() => null);
    if (this.status?.trial) await this.confirmTrial();
  }

  async set(mode: GpuMode) {
    this.status = await setGpuMode(mode);
  }

  async restart() {
    await build.flushAutosave();
    await relaunch();
  }

  private async confirmTrial() {
    const keep = await confirm.ask({
      title: m.gpu_trial_title(),
      message: m.gpu_trial_body(),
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
