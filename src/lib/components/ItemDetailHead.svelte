<script lang="ts">
  import type { ComponentProps } from "svelte";
  import ItemDetailActions from "./ItemDetailActions.svelte";
  import { m } from "$lib/paraglide/messages";

  let props: ComponentProps<typeof ItemDetailActions> = $props();
</script>

<div class="panel-head head">
  <span class="label">{m.items_item()}</span>
  <ItemDetailActions {...props} />
</div>

<style>
  .head {
    gap: 8px;
    padding-right: 4px;
  }
</style>
