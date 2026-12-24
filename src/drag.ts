import { startDrag } from "@crabnebula/tauri-plugin-drag";
import type { PointerEvent } from "react";
import { api, cacheFile, type Asset } from "./api";
import { pieceFile } from "./model";

/** True while a file is being dragged out, so dropping it back on the window does nothing. */
export const dragOut = { active: false };

export const filesOf = async (a: Asset): Promise<string[]> =>
  a.parentId ? [await pieceFile(a)] : a.kind === "material" ? (await api.maps(a.id)).map((m) => m.path) : [a.path];

/** A .gltf or .obj is only part of a model, so its other files go with it. */
const dragged = (a: Asset) => (!a.parentId && (a.ext === "gltf" || a.ext === "obj") ? api.dragFiles(a.id) : filesOf(a));

/** Pointer handlers that turn a press and pull into a real file drag. */
export function dragHandlers(get: () => { files: () => Promise<string[]>; icon: string }, say: (m: string) => void) {
  return {
    onPointerDown(e: PointerEvent<HTMLElement>) {
      if (e.button !== 0 || (e.target as HTMLElement).closest("button")) return;
      const from = { x: e.clientX, y: e.clientY };
      let held = true;
      const release = () => { held = false; stop(); };
      const move = async (m: globalThis.PointerEvent) => {
        if (Math.hypot(m.clientX - from.x, m.clientY - from.y) < 6) return;
        removeEventListener("pointermove", move);
        const { files, icon } = get();
        try {
          const item = await files();
          // Making a piece can take a moment. If the button is already up, a drag would drop it at random.
          if (!held) return;
          dragOut.active = true;
          await startDrag({ item, icon }, () => setTimeout(() => { dragOut.active = false; }, 300));
        } catch (x) {
          dragOut.active = false;
          say("Couldn't drag this: " + (x instanceof Error ? x.message : x));
        }
        stop();
      };
      const stop = () => { removeEventListener("pointermove", move); removeEventListener("pointerup", release); removeEventListener("pointercancel", release); };
      addEventListener("pointermove", move);
      addEventListener("pointerup", release);
      addEventListener("pointercancel", release);
    },
  };
}
/** group gives the other assets to take along when the one being dragged is part of a selection. */
export const dragAsset = (a: Asset, say: (m: string) => void, group?: (a: Asset) => Asset[]) =>
  dragHandlers(() => ({ files: async () => { const out: string[] = []; for (const x of group?.(a) ?? [a]) out.push(...await dragged(x)); return [...new Set(out)]; }, icon: cacheFile(a.thumb ? a.id + "-drag.png" : "drag.png") }), say);
