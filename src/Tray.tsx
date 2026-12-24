import { useState } from "react";
import { api, full, thumbUrl, tint, type Asset } from "./api";
import { sendToBlender } from "./blender";
import { Icon } from "./Icon";

/** The selection: adds up a scene's triangles, and acts on everything picked at once. */
export function Tray({ picks, onClear, say }: { picks: Asset[]; onClear: () => void; say: (m: string) => void }) {
  const [budget, setBudget] = useState(() => Number(localStorage.getItem("budget")) || 30000);
  const [tag, setTag] = useState<string | null>(null);
  const tris = picks.reduce((n, a) => n + (a.triangles ?? 0), 0);
  const ids = picks.map((a) => a.id);
  const run = (p: Promise<unknown>, done: string) => p.then(() => say(done)).catch((e) => say(String(e)));
  const many = picks.length + (picks.length === 1 ? " asset" : " assets");
  const addTag = () => { if (tag?.trim()) void run(api.addTags(ids, tag.split(",")), "Tagged " + many); setTag(null); };
  return (
    <div className="tray" role="region" aria-label="Selection">
      <div className="stack-pics">{picks.filter((a) => a.thumb).slice(-4).map((a) => <span className="pic" key={a.id} style={tint(a)}><img src={thumbUrl(a)} alt="" draggable={false} /></span>)}</div>
      <div className={"meter" + (tris > budget ? " over" : "")}>
        <span><b>{full(tris)}</b> of <input type="number" min={1} step={1000} value={budget} aria-label="Triangle budget" title="Your triangle budget"
          onChange={(e) => { const n = Math.max(1, Number(e.target.value)); setBudget(n); localStorage.setItem("budget", String(n)); }} /> triangles</span>
        <div><i style={{ width: Math.min(100, (tris / budget) * 100) + "%" }} /></div>
      </div>
      {tag === null ? <>
        <button onClick={() => setTag("")}>Tag</button>
        <button onClick={() => run(api.setFavorite(ids, true), "Added " + many + " to favorites")}>Favorite</button>
      </> : <input className="tag-in" autoFocus value={tag} placeholder="Tag, then Enter" aria-label="Tag for the selection" onChange={(e) => setTag(e.target.value)}
        onBlur={() => setTag(null)} onKeyDown={(e) => { if (e.key === "Enter") addTag(); if (e.key === "Escape") { e.stopPropagation(); setTag(null); } }} />}
      <button className="primary" onClick={() => sendToBlender(picks, say)}>Send {picks.length} to Blender</button>
      <button className="icon" onClick={onClear} aria-label="Clear selection" title="Clear selection"><Icon name="close" /></button>
    </div>
  );
}
