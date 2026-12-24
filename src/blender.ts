import { api, type Asset, type SentItem } from "./api";
import { filesOf } from "./drag";

/** Sends models, materials and images to the open Blender, or starts one. */
export async function sendToBlender(assets: Asset[], say: (m: string) => void) {
  const usable = assets.filter((a) => a.kind !== "audio");
  if (!usable.length) return say("Blender can't use sounds from here");
  try {
    const items: SentItem[] = [];
    for (const a of usable) {
      const files = a.kind === "material" ? (await api.maps(a.id)).map((m) => ({ path: m.path, kind: m.kind }))
        : (await filesOf(a)).map((path) => ({ path, kind: a.kind === "image" ? "color" : "model", alpha: !!a.alpha }));
      items.push({ name: a.name, kind: a.kind, files });
    }
    const what = usable.length === 1 ? usable[0].name : usable.length + " assets";
    say((await api.send(items)) ? "Starting Blender with " + what : "Sent " + what + " to Blender");
  } catch (e) { say(e instanceof Error ? e.message : String(e)); }
}
