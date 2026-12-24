import { open } from "@tauri-apps/plugin-dialog";
import { useEffect, useRef, useState } from "react";
import { api, folderName, full, type Overview } from "./api";

export function Settings({ info, onClose, say }: { info: Overview; onClose: () => void; say: (m: string) => void }) {
  const ref = useRef<HTMLDialogElement>(null);
  const [managed, setManaged] = useState(info.managed);
  const [dir, setDir] = useState(info.managedDir);
  const [linked, setLinked] = useState(info.blenderLinked);
  const [ai, setAi] = useState(info.ai.on);
  const [key, setKey] = useState("");
  const [skip, setSkip] = useState(() => new Set(info.roots.filter((r) => r.aiSkip).map((r) => r.id)));
  useEffect(() => ref.current?.showModal(), []);
  const pick = async () => { const d = await open({ directory: true, defaultPath: dir }); if (d) setDir(d); };
  const flip = (id: number) => { const n = new Set(skip); if (!n.delete(id)) n.add(id); setSkip(n); };
  const save = async () => {
    try {
      await api.saveStorage(managed, dir);
      if (linked !== info.blenderLinked) await api.linkBlender(linked);
      await api.saveAi(ai, key.trim() || null, [...skip]);
      say(linked && !info.blenderLinked ? "Saved. Restart any open Blender so it can receive assets" : "Settings saved");
      ref.current?.close();
    } catch (e) { say(String(e)); }
  };
  return (
    <dialog ref={ref} onClose={onClose} aria-labelledby="settings-title" className="settings">
      <h2 id="settings-title">Settings</h2>
      <div className="settings-body">
        <fieldset>
          <legend>When you add assets</legend>
          <label><input type="radio" name="storage" checked={!managed} onChange={() => setManaged(false)} />
            <span><b>Use existing folders</b>Files stay where they are. The library only keeps track of them.</span></label>
          <label><input type="radio" name="storage" checked={managed} onChange={() => setManaged(true)} />
            <span><b>Copy into a managed library</b>Files are copied into one folder. Your originals aren't changed.</span></label>
          {managed && <div className="dir"><code>{dir}</code><button onClick={pick}>Choose folder</button></div>}
        </fieldset>
        <fieldset>
          <legend>Blender</legend>
          {info.blender ? (
            <label><input type="checkbox" checked={linked} onChange={() => setLinked(!linked)} />
              <span><b>Send to any open Blender</b>Adds a small startup script to Blender. Without it, Send to Blender opens its own Blender window and keeps using that one.</span></label>
          ) : <p className="hint">Blender wasn't found. Install it and restart to send assets to it and preview .blend files.</p>}
        </fieldset>
        <fieldset>
          <legend>Styles and tags from Gemini</legend>
          <label><input type="checkbox" checked={ai} onChange={() => setAi(!ai)} />
            <span><b>Suggest styles and tags</b>Sends each asset's preview picture, type and name to Google. On Google's free plan, they may use it to improve their products. Sounds are never sent.</span></label>
          {ai && <>
            <label className="stack">Gemini API key
              <input type="password" value={key} onChange={(e) => setKey(e.target.value)} autoComplete="off" placeholder={info.ai.hasKey ? "Saved. Paste a new one to replace it" : "Paste your key"} /></label>
            {info.ai.hasKey && <div><button onClick={() => api.saveAi(false, "", [...skip]).then(() => { setAi(false); say("Key removed"); }).catch((e) => say(String(e)))}>Remove saved key</button></div>}
            <div className="projects-on"><p>Projects to include</p>
              {info.roots.map((r) => <label key={r.id}><input type="checkbox" checked={!skip.has(r.id)} onChange={() => flip(r.id)} /><span>{folderName(r)}</span></label>)}
            </div>
            <p className="hint">{full(info.ai.left)} assets waiting. Up to 5,000 a day. Styles you've picked yourself are never changed.</p>
          </>}
          {info.ai.note && <p className="hint">{info.ai.note}</p>}
        </fieldset>
      </div>
      <footer><button onClick={() => ref.current?.close()}>Cancel</button><button className="primary" onClick={save}>Save settings</button></footer>
    </dialog>
  );
}
