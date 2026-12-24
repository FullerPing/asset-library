import { convertFileSrc } from "@tauri-apps/api/core";
import { confirm } from "@tauri-apps/plugin-dialog";
import { useEffect, useMemo, useRef, useState } from "react";
import { api, cacheFile, type Asset } from "./api";
import { suggest, type Piece, type Unit } from "./split";
import { Viewer } from "./Viewer";

/** Lets the user check, merge, separate and rename the pieces of a file before saving them. */
export function Pieces({ fileId, onClose, onSaved, say }: { fileId: number; onClose: () => void; onSaved: () => void; say: (m: string) => void }) {
  const ref = useRef<HTMLDialogElement>(null);
  const [asset, setAsset] = useState<Asset | null>(null);
  const [units, setUnits] = useState<Unit[]>([]);
  const [split, setSplit] = useState(false);
  const [list, setList] = useState<Piece[]>([]);
  const [chosen, setChosen] = useState<Set<number>>(new Set([0]));
  useEffect(() => {
    ref.current?.showModal();
    Promise.all([api.get(fileId), api.splitInfo(fileId)]).then(([a, s]) => {
      setUnits(JSON.parse(s.units));
      setList(JSON.parse(s.plan));
      setSplit(s.state === "auto" || s.state === "user");
      setAsset(a);
      ref.current?.focus();
    }).catch((e) => { say(String(e)); onClose(); });
  }, [fileId]);

  const keys = useMemo(() => [...chosen].flatMap((i) => list[i]?.keys ?? []), [chosen, list]);
  const picked = [...chosen].sort((a, b) => a - b).filter((i) => list[i]);
  const merge = () => {
    const first = list[picked[0]];
    const joined = { name: first.name, keys: picked.flatMap((i) => list[i].keys), tags: [...new Set(picked.flatMap((i) => list[i].tags))] };
    setList(list.flatMap((p, i) => (i === picked[0] ? [joined] : chosen.has(i) ? [] : [p])));
    setChosen(new Set([picked[0]]));
  };
  const separate = () => {
    const names = new Map(units.map((u) => [u.key, u.name]));
    setList(list.flatMap((p, i) => (chosen.has(i) && p.keys.length > 1 ? p.keys.map((k) => ({ name: names.get(k) ?? k, keys: [k], tags: p.tags })) : [p])));
    setChosen(new Set());
  };
  const auto = () => { const s = suggest(units, asset?.name).pieces; setList(s.length ? s : units.map((u) => ({ name: u.name, keys: [u.key], tags: [] }))); setChosen(new Set([0])); };
  const finish = (plan: string | null, done: string) => api.arrange(fileId, plan).then(() => { say(done); onSaved(); onClose(); }).catch((e) => say(String(e)));
  const save = () => {
    if (list.some((p) => !p.name.trim())) return say("Give every piece a name first");
    void finish(JSON.stringify(list), "Saving " + list.length + " pieces");
  };

  return (
    <dialog ref={ref} className="pieces" tabIndex={-1} onClose={onClose} aria-labelledby="pieces-title">
      <header><h2 id="pieces-title">Pieces in {asset?.name ?? "this file"}</h2>
        <p className="hint">Click a piece to see it. Hold Ctrl to choose several, then merge them. The original file isn't changed.</p></header>
      <div className="pieces-body">
        <ul>
          {list.map((p, i) => (
            <li key={p.keys[0]} className={chosen.has(i) ? "on" : ""} onClick={(e) => {
              const n = new Set(e.ctrlKey || e.metaKey ? chosen : []);
              if (!n.delete(i)) n.add(i);
              setChosen(n);
            }}>
              <input value={p.name} aria-label={"Name of piece " + (i + 1)} onFocus={() => { if (!chosen.has(i)) setChosen(new Set([i])); }} onClick={(e) => { if (!e.ctrlKey) e.stopPropagation(); }}
                onChange={(e) => setList(list.map((x, j) => (j === i ? { ...x, name: e.target.value } : x)))} />
              <small>{p.keys.length === 1 ? "1 object" : p.keys.length + " objects"}</small>
            </li>
          ))}
        </ul>
        <div>
          {asset && <Viewer asset={asset} keys={keys} />}
          <div className="actions">
            <button onClick={merge} disabled={picked.length < 2}>Merge {picked.length > 1 ? picked.length : ""} pieces</button>
            <button onClick={separate} disabled={!picked.some((i) => list[i].keys.length > 1)}>Separate objects</button>
            <button onClick={auto}>Group by name</button>
          </div>
        </div>
      </div>
      <footer>
        {split && <button className="apart" onClick={async () => {
          if (await confirm("Keep this as one file? Tags and styles on its pieces will be lost.")) void finish(null, "Showing this as one file again");
        }}>Keep as one file</button>}
        <button onClick={() => ref.current?.close()}>Cancel</button>
        <button className="primary" onClick={save} disabled={!list.length}>Save {list.length} pieces</button>
      </footer>
    </dialog>
  );
}

export const mapThumb = (id: number) => convertFileSrc(cacheFile(id + ".png"));
