import { engine, gggLinkedCharacter, type CharacterSource, type ReimportOptions } from "$lib/engine.svelte";
import { build } from "$lib/state/build.svelte";
import { ggg } from "$lib/state/ggg.svelte";
import { m } from "$lib/paraglide/messages";

const CHECKPOINT = "account update";

type Update = { name: string; generation: number; edits: number };
type Source = { name: string; data: string } & CharacterSource;

class CharacterSync {
  options = $state<ReimportOptions>({ tree: true, gear: true, deleteJewels: true, deleteEquipment: true, deleteSkills: true, ignoreWeaponSwap: false });
  busy = $state(false);
  private last = $state<Update | null>(null);

  get available(): boolean {
    return build.info?.characterLinked === true && ggg.account !== null;
  }

  /** The last update, while the same build is open and Undo can still restore it. */
  get done(): Update | null {
    const l = this.last;
    return l && build.info?.generation === l.generation ? l : null;
  }

  /** Updates the open build from its own character, or from `from` when a character is picked by hand. */
  async update(from?: () => Promise<Source>) {
    if (!(from ? build.info : this.available) || this.busy || build.busy > 0) return;
    if (!this.options.tree && !this.options.gear) return;
    const untouched = this.done !== null && build.userEdits === this.done.edits;
    const ok = await build.confirmLoss(
      build.info?.unsaved && !untouched
        ? {
            title: m.import_sync_unsaved_title(),
            message: m.import_sync_unsaved_message(),
            ok: m.import_sync_unsaved_ok(),
            cancel: m.import_sync_unsaved_cancel(),
          }
        : null,
    );
    if (!ok) return;
    this.busy = true;
    try {
      const { name, data, realm, account }: Source = await (from ?? gggLinkedCharacter)();
      await engine.checkpoint(CHECKPOINT);
      const info = await build.run(() => engine.importCharacterInto({ data, ...this.options, realm, account }));
      if (info) {
        this.last = { name, generation: info.generation, edits: build.userEdits };
        build.say(m.import_reimported({ name }));
      }
    } catch (e) {
      build.error = String(e);
      await ggg.sync();
    } finally {
      this.busy = false;
    }
  }

  async undo() {
    const l = this.done;
    if (!l || build.busy > 0) return;
    const ok = await build.confirmLoss(
      build.userEdits > l.edits
        ? {
            title: m.import_sync_undo_title(),
            message: m.import_sync_undo_message(),
            ok: m.import_sync_undo(),
            cancel: m.import_sync_undo_cancel(),
          }
        : null,
    );
    if (!ok) return;
    if (await build.run(() => engine.rollback(CHECKPOINT))) {
      this.last = null;
      build.say(m.import_sync_undone({ name: l.name }));
    }
  }
}

export const characterSync = new CharacterSync();
