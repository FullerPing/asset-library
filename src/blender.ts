import { api, type Asset, type BlenderWindow, type SentItem } from "./api";
import { filesOf } from "./drag";

/** Asks where to send: an open Blender's id, "new" for another window, or "link" to turn linking on. Null when cancelled. */
function choose(open: BlenderWindow[], unlinked: number, linking: boolean): Promise<string | null> {
  return new Promise((done) => {
    const dialog = document.createElement("dialog");
    const make = (tag: string, text: string) => Object.assign(document.createElement(tag), { textContent: text });
    const option = (value: string, name: string, detail: string) => {
      const button = make("button", "");
      button.append(make("b", name), make("small", detail));
      button.onclick = () => dialog.close(value);
      return button;
    };
    const title = Object.assign(make("h2", "Send to which Blender?"), { id: "chooser-title" });
    dialog.className = "chooser";
    dialog.setAttribute("aria-labelledby", title.id);
    dialog.append(title, ...open.map((b, i) => option(String(b.id), b.name, [b.detail, i === 0 && open.length > 1 ? "used last" : ""].filter(Boolean).join(" · "))));
    if (unlinked) {
      const which = unlinked === 1 ? "A Blender you opened" : unlinked + " Blenders you opened";
      dialog.append(Object.assign(make("p", which + " can't receive yet. " + (linking ? "Restart it to link it." : "Linking adds a small startup script to Blender.")), { className: "hint" }));
      if (!linking) dialog.append(option("link", "Link my Blenders", "Then restart the ones already open"));
    }
    if (!open.length) dialog.append(option("new", "Open a new Blender", "And send there"));
    dialog.append(Object.assign(make("button", "Cancel"), { className: "link", onclick: () => dialog.close() }));
    dialog.onclose = () => { dialog.remove(); done(dialog.returnValue || null); };
    document.body.append(dialog);
    dialog.showModal();
  });
}

/** Sends models, materials and images to the open Blender, or starts one. */
export async function sendToBlender(assets: Asset[], say: (m: string) => void) {
  const usable = assets.filter((a) => a.kind !== "audio");
  if (!usable.length) return say("Blender can't use sounds from here");
  try {
    const { open, unlinked, linking } = await api.blenders();
    let target: number | null = null;
    if (open.length > 1 || unlinked) {
      const picked = await choose(open, unlinked, linking);
      if (picked === null) return;
      if (picked === "link") {
        await api.linkBlender(true);
        return say("Linked. Restart your open Blender, then send again");
      }
      if (picked !== "new") target = Number(picked);
    }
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
