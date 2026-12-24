import { api, type Asset, type BlenderWindow, type SentItem } from "./api";
import { filesOf } from "./drag";

/** Asks which of several open Blenders to send to. Null when cancelled. */
function choose(open: BlenderWindow[]): Promise<number | null> {
  return new Promise((done) => {
    const dialog = document.createElement("dialog");
    const make = (tag: string, text: string) => Object.assign(document.createElement(tag), { textContent: text });
    const title = Object.assign(make("h2", "Send to which Blender?"), { id: "chooser-title" });
    dialog.className = "chooser";
    dialog.setAttribute("aria-labelledby", title.id);
    dialog.append(title, ...open.map((b, i) => {
      const button = make("button", "");
      button.append(make("b", b.name), make("small", [b.detail, i === 0 ? "used last" : ""].filter(Boolean).join(" · ")));
      button.onclick = () => dialog.close(String(b.id));
      return button;
    }), Object.assign(make("button", "Cancel"), { className: "link", onclick: () => dialog.close() }));
    dialog.onclose = () => { dialog.remove(); done(dialog.returnValue ? Number(dialog.returnValue) : null); };
    document.body.append(dialog);
    dialog.showModal();
  });
}

/** Sends models, materials and images to the open Blender, or starts one. */
export async function sendToBlender(assets: Asset[], say: (m: string) => void) {
  const usable = assets.filter((a) => a.kind !== "audio");
  if (!usable.length) return say("Blender can't use sounds from here");
  try {
    const open = await api.blenders();
    const target = open.length > 1 ? await choose(open) : null;
    if (open.length > 1 && target === null) return;
    const items: SentItem[] = [];
    for (const a of usable) {
      const files = a.kind === "material" ? (await api.maps(a.id)).map((m) => ({ path: m.path, kind: m.kind }))
        : (await filesOf(a)).map((path) => ({ path, kind: a.kind === "image" ? "color" : "model", alpha: !!a.alpha }));
      items.push({ name: a.name, kind: a.kind, files });
    }
    const what = usable.length === 1 ? usable[0].name : usable.length + " assets";
    say((await api.send(items, target)) ? "Starting Blender with " + what : "Sent " + what + " to Blender");
  } catch (e) { say(e instanceof Error ? e.message : String(e)); }
}
