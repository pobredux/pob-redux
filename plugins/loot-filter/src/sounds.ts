import type { Sound } from "./loot-filter";

const files = import.meta.glob<string>("./sounds/alert-*.mp3", { eager: true, query: "?url", import: "default" });
const urls = new Map(Object.entries(files).map(([path, url]) => [Number(path.match(/alert-(\d+)/)![1]), url]));
let playing: HTMLAudioElement | undefined;

export function playSound(sound: Sound) {
  const url = urls.get(sound.id);
  if (!url) return;
  playing?.pause();
  const audio = new Audio(url);
  audio.volume = Math.min(Math.max(sound.volume, 0), 300) / 300;
  playing = audio;
  audio.play().catch(() => {});
}
