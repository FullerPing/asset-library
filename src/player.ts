import { convertFileSrc } from "@tauri-apps/api/core";
import { useSyncExternalStore } from "react";
import type { Asset } from "./api";

// One player for the whole app, so starting a sound stops the previous one.
const el = new Audio();
let state = { id: 0, playing: false, progress: 0, error: "" };
const listeners = new Set<() => void>();
const set = (p: Partial<typeof state>) => { state = { ...state, ...p }; listeners.forEach((l) => l()); };
const tick = () => {
  set({ progress: el.duration ? el.currentTime / el.duration : 0 });
  if (!el.paused) requestAnimationFrame(tick);
};
el.onplay = () => { set({ playing: true }); tick(); };
el.onpause = () => set({ playing: false });
el.onended = () => set({ playing: false, progress: 0 });

function load(a: Asset) {
  if (state.id === a.id) return;
  el.src = convertFileSrc(a.path);
  set({ id: a.id, progress: 0, error: "" });
}
const play = () => el.play().catch((e: Error) => {
  if (e.name !== "AbortError") set({ playing: false, error: "This format can't be played here" });
});
export const player = {
  toggle(a: Asset) {
    if (state.id === a.id && !el.paused) return el.pause();
    load(a);
    void play();
  },
  seek(a: Asset, at: number) {
    load(a);
    const go = () => { el.currentTime = at * el.duration; void play(); };
    if (el.readyState > 0) go(); else el.addEventListener("loadedmetadata", go, { once: true });
  },
};
export function usePlayer(a: Asset) {
  const s = useSyncExternalStore((l) => (listeners.add(l), () => listeners.delete(l)), () => state);
  return s.id === a.id ? s : { id: 0, playing: false, progress: 0, error: "" };
}
