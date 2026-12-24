import { save } from "@tauri-apps/plugin-dialog";
import { useEffect, useState } from "react";
import { api, bytes, cacheFile, fileOf, full, imageUrl, time, tint, type Asset, type Count, type MapFile } from "./api";
import { sendToBlender } from "./blender";
import { dragHandlers } from "./drag";
import { Waveform } from "./Grid";
import { pieceFile } from "./model";
import { mapThumb } from "./Pieces";
import { Viewer } from "./Viewer";
import { usePlayer, player } from "./player";
import { Icon } from "./Icon";

function AudioView({ asset }: { asset: Asset }) {
  const p = usePlayer(asset);
  return (
    <div className="stage audio-stage">
      <Waveform asset={asset} progress={p.progress} onSeek={(at) => player.seek(asset, at)} />
      <button className="play big" onClick={() => player.toggle(asset)} aria-label={p.playing ? "Pause" : "Play"}>
        <Icon name={p.playing ? "pause" : "play"} />
      </button>
      {p.error && <p className="stage-note">{p.error}</p>}
    </div>
  );
}

function MapList({ asset, say }: { asset: Asset; say: (m: string) => void }) {
  const [maps, setMaps] = useState<MapFile[]>([]);
  useEffect(() => { api.maps(asset.id).then(setMaps).catch(() => setMaps([])); }, [asset.id, asset.thumb]);
  if (!maps.length) return null;
  return (
    <section className="map-files">
      <h3>{asset.kind === "material" ? "Texture files" : "Matching texture files"}</h3>
      {maps.map((m) => (
        <div key={m.id} title={m.path} {...dragHandlers(() => ({ files: async () => [m.path], icon: cacheFile(m.id + "-drag.png") }), say)}>
          <img src={mapThumb(m.id)} alt="" draggable={false} /><span>{m.path.split("\\").pop()}</span><small>{m.width ? m.width + " × " + m.height : ""}</small>
        </div>
      ))}
    </section>
  );
}

function facts(a: Asset): [string, string][] {
  const out: [string, string][] = [];
  if (a.status === "ready" && a.kind === "model") {
    out.push(["Triangles", full(a.triangles ?? 0)], ["Vertices", full(a.vertices ?? 0)]);
    if (a.dims) out.push(["Size", a.dims.map((d) => Number(d.toPrecision(3))).join(" × ") + (a.unit ? " " + a.unit : " units")]);
    out.push(["Materials", String(a.materials)], ["Textures", a.textures ? a.textures + ", up to " + a.maxTexture + " px" : "None"]);
    out.push(["Rigged", a.rigged ? "Yes" : "No"], ["Animated", a.animated ? "Yes" : "No"]);
  }
  if (a.status === "ready" && a.kind === "material") out.push(["Resolution", a.maxTexture + " px"], ["Maps", String(a.textures)]);
  if (a.status === "ready" && a.kind === "image") out.push(["Resolution", a.width + " × " + a.height], ["Transparency", a.alpha ? "Yes" : "No"]);
  if (a.status === "ready" && a.kind === "audio")
    out.push(["Length", time(a.duration ?? 0)], ["Sample rate", (a.sampleRate ?? 0) / 1000 + " kHz"], ["Channels", a.channels === 1 ? "Mono" : a.channels === 2 ? "Stereo" : String(a.channels)]);
  if (a.kind !== "material") out.push(["Format", a.ext.toUpperCase()]);
  out.push([a.parentId ? "Whole file" : "File size", bytes(a.size)], ["Modified", new Date(a.mtime).toLocaleDateString()]);
  return out;
}

export function Detail({ asset, styles, onClose, onPieces, say }: { asset: Asset; styles: Count[]; onClose: () => void; onPieces: (fileId: number) => void; say: (m: string) => void }) {
  const [tag, setTag] = useState("");
  const [saving, setSaving] = useState(false);
  const [sending, setSending] = useState(false);
  const [style, setStyle] = useState(asset.style ?? "");
  useEffect(() => { setTag(""); }, [asset.id]);
  useEffect(() => { setStyle(asset.style ?? ""); }, [asset.id, asset.style]);
  const run = (p: Promise<unknown>, done?: string) => p.then(() => done && say(done)).catch((e) => say(String(e)));
  const saveStyle = () => { if (style.trim() !== (asset.style ?? "")) void run(api.setStyle(asset.id, style)); };
  const savePiece = async () => {
    const dest = await save({ defaultPath: asset.name + ".glb", filters: [{ name: "GLB model", extensions: ["glb"] }] });
    if (!dest) return;
    setSaving(true);
    await run(pieceFile(asset).then(() => api.exportPiece(asset.id, dest)), "Saved " + asset.name + ".glb");
    setSaving(false);
  };
  const canShow = asset.kind !== "model" || asset.ext !== "blend" || asset.modelSrc;

  return (
    <aside className="detail" style={tint(asset)} aria-label="Asset details">
      {asset.status === "error" && asset.kind !== "audio" ? (
        <div className="stage"><p className="stage-note">{asset.error}</p></div>
      ) : !canShow ? (
        <div className="stage"><p className="stage-note">Blender is opening this file…</p></div>
      ) : asset.kind === "model" || asset.kind === "material" ? (
        <Viewer key={asset.id + ":" + asset.mtime} asset={asset} />
      ) : asset.kind === "image" ? (
        <div className={"stage" + (asset.alpha ? " checker" : "")}>
          {asset.status === "ready" ? <img src={imageUrl(asset)} alt={asset.name} /> : <p className="stage-note">Reading image…</p>}
        </div>
      ) : (
        <AudioView asset={asset} />
      )}
      <div className="detail-body">
        <header>
          <h2>{asset.name}</h2>
          <button className={"icon heart" + (asset.favorite ? " on" : "")} title="Favorite" aria-pressed={asset.favorite} aria-label="Favorite" onClick={() => run(api.setFavorite([asset.id], !asset.favorite))}><Icon name="heart" /></button>
          <button className="icon" onClick={onClose} aria-label="Close details"><Icon name="close" /></button>
        </header>
        <div className="actions">
          {asset.kind !== "audio" && <button className="primary" disabled={sending} onClick={() => { setSending(true); void sendToBlender([asset], say).then(() => setSending(false)); }}>{sending ? "Sending…" : "Send to Blender"}</button>}
          <button onClick={() => run(api.reveal(asset.id))}>Show in folder</button>
          <button onClick={() => run(navigator.clipboard.writeText(fileOf(asset)), "Path copied")}>Copy path</button>
          {(asset.kind === "image" || asset.kind === "material") && <button onClick={() => run(api.setPreview(asset.id, !asset.preview), asset.preview ? "Moved back to " + (asset.kind === "image" ? "Images" : "Materials") : "Moved to Hidden previews")}>{asset.preview ? "Show in library" : "Hide as preview"}</button>}
          {asset.parentId && <button onClick={savePiece} disabled={saving}>{saving ? "Saving…" : "Save as .glb"}</button>}
          {asset.status === "error" && <button onClick={() => run(api.retry(asset.id))}>Try again</button>}
        </div>
        {asset.parentId && <p className="note">Part of {fileOf(asset).split("\\").pop()} <button onClick={() => onPieces(asset.parentId!)}>Edit pieces</button></p>}
        {(asset.split === "offer" || asset.split === "whole") && <p className="note">This file holds several objects. <button onClick={() => onPieces(asset.id)}>Split into pieces</button></p>}
        <dl>{facts(asset).map(([k, v]) => <div key={k}><dt>{k}</dt><dd>{v}</dd></div>)}</dl>
        {(asset.kind === "material" || asset.kind === "model") && <MapList asset={asset} say={say} />}
        {asset.styleHint && <p className="note">Gemini thinks this is {asset.styleHint}, but isn't sure.
          <span><button onClick={() => run(api.setStyle(asset.id, asset.styleHint!))}>Use it</button> <button onClick={() => run(api.setStyle(asset.id, ""))}>Dismiss</button></span></p>}
        <label className="field">Style
          <input value={style} list="styles" placeholder="Low-poly, realistic…" onChange={(e) => setStyle(e.target.value)} onBlur={saveStyle}
            onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()} />
          <datalist id="styles">{styles.map((s) => <option key={s.name} value={s.name} />)}</datalist>
        </label>
        <label className="field">Tags
          <input value={tag} placeholder="Type a tag and press Enter" onChange={(e) => setTag(e.target.value)}
            onKeyDown={(e) => {
              if (e.key !== "Enter" || !tag.trim()) return;
              void run(api.setTags(asset.id, [...asset.tags, ...tag.split(",")]));
              setTag("");
            }} />
        </label>
        {asset.tags.length > 0 && (
          <div className="tags">
            {asset.tags.map((t) => (
              <button key={t} aria-label={"Remove tag " + t} onClick={() => run(api.setTags(asset.id, asset.tags.filter((x) => x !== t)))}>{t}<Icon name="close" /></button>
            ))}
          </div>
        )}
        <p className="path">{fileOf(asset)}</p>
      </div>
    </aside>
  );
}
