import type { Attachment } from "svelte/attachments";

class DialogLayer {
  host = $state<HTMLElement | null>(null);

  attach: Attachment<HTMLElement> = (node) => {
    this.host = node;
    return () => {
      if (this.host === node) this.host = null;
    };
  };
}

export const dialogLayer = new DialogLayer();
