<script lang="ts">
  let { size = 12, label }: { size?: number; label?: string } = $props();
</script>

<span class="spinner" style:width="{size}px" style:height="{size}px" role={label ? "status" : undefined} aria-label={label} aria-hidden={label ? undefined : "true"}></span>

<style>
  .spinner {
    display: inline-block;
    flex: none;
    box-sizing: border-box;
    border: 1.5px solid color-mix(in oklab, currentColor 25%, transparent);
    border-top-color: currentColor;
    border-radius: 50%;
    animation: spinner-turn 700ms linear infinite;
  }
  @keyframes spinner-turn {
    to {
      transform: rotate(360deg);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .spinner {
      animation: pulse 1.4s ease-in-out infinite;
    }
  }
</style>
