import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { confirm, open } from "@tauri-apps/plugin-dialog";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { api, folderName, full, headline, KINDS, setCacheDir, thumbUrl, tint, type Asset, type Cover, type Kind, type Overview, type Query, type Root } from "./api";
import { sendToBlender } from "./blender";
import { Detail } from "./Detail";
import { dragOut } from "./drag";
import { Grid, Shelf, type Actions } from "./Grid";
import { Icon, Logo } from "./Icon";
import { Pieces } from "./Pieces";
import { Settings } from "./Settings";
import { closeSidekick, openSidekick } from "./sidekick";
import { Tray } from "./Tray";

const PAGE = 120;
const RANGES: Record<Kind, [string, number | null, number | null][]> = {
  model: [["Under 1k tris", null, 1000], ["1k–10k", 1000, 10000], ["10k–100k", 10000, 100000], ["Over 100k", 100000, null]],
  material: [["Under 1K", null, 1000], ["1K", 1000, 2000], ["2K", 2000, 4000], ["4K and up", 4000, null]],
  image: [["Under 512 px", null, 512], ["512 px–1K", 512, 2000], ["2K", 2000, 4000], ["4K and up", 4000, null]],
  audio: [["Under 2 s", null, 2], ["2–30 s", 2, 30], ["Over 30 s", 30, null]],
};
const SORTS: [string, string, Kind | null, boolean][] = [
  ["name", "Name", null, false], ["added", "Date added", null, true], ["modified", "Date modified", null, true], ["size", "File size", null, true],
  ["style", "Style", null, false], ["triangles", "Triangles", "model", true], ["resolution", "Resolution", "image", true], ["duration", "Length", "audio", true],
];
const start: Query = { text: "", kind: null, rootId: null, style: null, tag: null, previews: false, favorites: false, review: false, min: null, max: null, sort: "name", desc: false, offset: 0, limit: PAGE };
const label = (k: Kind) => KINDS.find((x) => x[0] === k)![1];

const Pic = ({ cover }: { cover: Cover | null }) => (
  <span className="pic" style={tint(cover ?? { hue: null, sat: null })}>{cover && <img src={thumbUrl(cover)} alt="" draggable={false} />}</span>
);

function WindowButtons() {
  const w = getCurrentWindow();
  return (
    <div className="window-buttons">
      <button onClick={() => w.minimize()} aria-label="Minimize"><svg viewBox="0 0 10 10"><path d="M0 5h10" /></svg></button>
      <button onClick={() => w.toggleMaximize()} aria-label="Maximize or restore"><svg viewBox="0 0 10 10"><path d="M.5.5h9v9h-9z" /></svg></button>
      <button onClick={() => w.close()} aria-label="Close"><svg viewBox="0 0 10 10"><path d="M0 0l10 10M10 0L0 10" /></svg></button>
    </div>
  );
}

export function App() {
  const [info, setInfo] = useState<Overview | null>(null);
  const [q, setQ] = useState(start);
  const [text, setText] = useState("");
  const [page, setPage] = useState<{ total: number; items: Asset[] }>({ total: 0, items: [] });
  const [selected, setSelected] = useState<Asset | null>(null);
  const [settings, setSettings] = useState(false);
  const [pieces, setPieces] = useState<number | null>(null);
  const [dropping, setDropping] = useState(false);
  const [adding, setAdding] = useState(false);
  const [toast, setToast] = useState("");
  /** Lists a whole project (or everything) in one wall instead of shelves. */
  const [all, setAll] = useState(false);
  const [tick, setTick] = useState(0);
  const [picks, setPicks] = useState<Map<number, Asset>>(new Map());
  const [side, setSide] = useState(false);
  const [theme, setTheme] = useState(() => localStorage.getItem("theme") ?? "dark");
  const [size, setSize] = useState(() => Number(localStorage.getItem("tile")) || 148);
  const picksRef = useRef(picks);
  picksRef.current = picks;
  const lastPick = useRef<number | null>(null);
  const search = useRef<HTMLInputElement>(null);
  const ask = useRef(0);
  const shown = useRef(0);
  const selectedId = useRef<number | null>(null);
  selectedId.current = selected?.id ?? null;
  const qRef = useRef(q);
  qRef.current = q;

  const say = useCallback((m: string) => setToast(m), []);
  useEffect(() => { if (!toast) return; const t = setTimeout(() => setToast(""), 6000); return () => clearTimeout(t); }, [toast]);

  const load = useCallback(async () => {
    const n = ++ask.current;
    try {
      const o = await api.overview();
      setCacheDir(o.cacheDir);
      const asked = qRef.current;
      const p = await api.query(asked);
      const id = selectedId.current;
      const s = id === null ? null : await api.get(id).catch(() => null);
      // A slow load still counts if nothing newer has arrived, or a busy library would never refresh.
      if (n < shown.current || asked !== qRef.current) return;
      shown.current = n;
      setInfo(o);
      setPage(p);
      // Selected assets keep up with what has been read since they were picked.
      setPicks((old) => (p.items.some((a) => old.has(a.id)) ? new Map([...old, ...p.items.filter((a) => old.has(a.id)).map((a) => [a.id, a] as const)]) : old));
      setTick((t) => t + 1);
      if (selectedId.current === id) setSelected(s);
    } catch (e) { say(String(e)); }
  }, [say]);

  useEffect(() => { void load(); }, [q, load]);
  useEffect(() => { const t = setTimeout(() => setQ((v) => (v.text === text ? v : { ...v, text, limit: PAGE })), 150); return () => clearTimeout(t); }, [text]);

  // Many files can finish at once, so refresh at most every 600 ms.
  useEffect(() => {
    let timer = 0;
    const off = listen("library-changed", () => { timer ||= window.setTimeout(() => { timer = 0; void load(); }, 600); });
    return () => { clearTimeout(timer); void off.then((f) => f()); };
  }, [load]);

  const add = useCallback(async (paths: string[], copy: boolean) => {
    setAdding(true);
    try { await api.add(paths, copy); } catch (e) { say(String(e)); }
    setAdding(false);
    void load();
  }, [load, say]);

  useEffect(() => {
    const off = getCurrentWebview().onDragDropEvent(({ payload }) => {
      if (dragOut.active) return;
      if (payload.type === "enter") setDropping(payload.paths.length > 0);
      if (payload.type === "leave") setDropping(false);
      if (payload.type === "drop") { setDropping(false); if (payload.paths.length) void add(payload.paths, true); }
    });
    return () => { void off.then((f) => f()); };
  }, [add]);

  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (e.ctrlKey && e.key === "f") { e.preventDefault(); search.current?.select(); }
      if (e.key === "Escape" && !document.querySelector("dialog[open]")) { if (selectedId.current !== null) setSelected(null); else setPicks(new Map()); }
    };
    addEventListener("keydown", key);
    return () => removeEventListener("keydown", key);
  }, []);

  const pick = async (directory: boolean) => {
    const r = await open({ directory, multiple: true });
    if (r?.length) void add(r, !directory);
  };
  useEffect(() => { document.documentElement.dataset.theme = theme; localStorage.setItem("theme", theme); }, [theme]);
  useEffect(() => { localStorage.setItem("tile", String(size)); }, [size]);
  const filter = (p: Partial<Query>) => setQ((v) => ({ ...v, limit: PAGE, ...p }));
  const select = useCallback((id: number) => { selectedId.current = id; api.get(id).then(setSelected).catch((e) => say(String(e))); }, [say]);

  /** Opens a place in the library. The search and filters start over. */
  const go = (p: Partial<Query>, whole = false) => { setText(""); setAll(whole); setQ({ ...start, ...p }); };
  const act = useMemo<Actions>(() => ({
    select, say,
    pick: (a, range) => setPicks((old) => {
      const n = new Map(old);
      const from = range?.findIndex((x) => x.id === lastPick.current) ?? -1;
      if (range && from >= 0) {
        const to = range.findIndex((x) => x.id === a.id);
        for (const x of range.slice(Math.min(from, to), Math.max(from, to) + 1)) n.set(x.id, x);
      } else if (!n.delete(a.id)) n.set(a.id, a);
      lastPick.current = a.id;
      return n;
    }),
    favorite: (a) => void api.setFavorite([a.id], !a.favorite).catch((e) => say(String(e))),
    group: (a) => (picksRef.current.has(a.id) ? [...picksRef.current.values()] : [a]),
  }), [select, say]);
  const sidekick = async (on: boolean) => {
    try {
      await (on ? openSidekick() : closeSidekick());
      setSide(on);
      if (on && (q.favorites || q.review || q.previews)) go({});
    } catch (e) { say(String(e)); }
  };

  if (!info) return null;
  const root = info.roots.find((r) => r.id === q.rootId);
  const count = (k: Kind) => info.kinds.find((x) => x.name === k)?.count ?? 0;
  const empty = info.roots.length === 0;
  const filtered = !!(q.text || q.style || q.tag || q.min !== null || q.max !== null);
  const special = q.previews ? "Hidden previews" : q.favorites ? "Favorites" : q.review ? "Needs review" : "";
  const shelves = !filtered && !special && !q.kind && !all && !side;
  const busy = adding ? "Adding files…" : info.scanning ? "Checking folders…" : info.pending ? full(info.pending) + " previews to go"
    : info.ai.note || (info.ai.on && info.ai.left ? full(info.ai.left) + " assets to sort" : "");
  const chosen = [...picks.values()];
  const shelf = { tick, selected: selected?.id ?? null, picks, act };
  const remove = async (r: Root) => {
    if (!(await confirm("Remove " + folderName(r) + " from the library? Its tags and styles will be lost. The files stay on your PC."))) return;
    if (q.rootId === r.id) go({});
    api.removeRoot(r.id).catch((e) => say(String(e)));
  };

  const searchBox = (
    <label className="search"><Icon name="search" />
      <input ref={search} type="search" value={text} onChange={(e) => setText(e.target.value)} placeholder={"Search " + (root ? folderName(root) : full(info.kinds.reduce((n, k) => n + k.count, 0)) + " assets")} aria-label="Search assets" />
    </label>
  );
  const overlays = <>
    {pieces !== null && <Pieces fileId={pieces} onClose={() => setPieces(null)} onSaved={() => setSelected(null)} say={say} />}
    {settings && <Settings info={info} onClose={() => setSettings(false)} say={say} />}
    {dropping && <div className="drop">Drop to copy into your library</div>}
    {toast && <div className="toast" role="alert">{toast}<button className="icon" onClick={() => setToast("")} aria-label="Dismiss"><Icon name="close" /></button></div>}
  </>;
  const results = page.total === 0 ? (
    <div className="empty"><h1>{info.scanning ? "Looking for assets…" : filtered ? "Nothing matches" : "Nothing here yet"}</h1>
      <p>{info.scanning ? "They'll show up here as they're found." : filtered ? "Try fewer words or clear the filters." : q.favorites ? "Use the heart on an asset to keep it here." : "Assets of this type will show up here."}</p>
      {filtered && !info.scanning && <button onClick={() => { setText(""); filter({ text: "", style: null, tag: null, min: null, max: null }); }}>Clear search and filters</button>}</div>
  ) : (
    <Grid key={JSON.stringify({ ...q, limit: 0 })} items={page.items} total={page.total} selected={selected?.id ?? null} picks={picks} act={act}
      onMore={() => { if (page.items.length < page.total && q.limit <= page.items.length) setQ((v) => ({ ...v, limit: v.limit + PAGE })); }} />
  );

  if (side) return (
    <div className="app sidekick">
      <header className="top" data-tauri-drag-region>
        <Logo /><span className="grow" data-tauri-drag-region />
        <button className="tool" onClick={() => sidekick(false)}><Icon name="full" />Full window</button>
        <WindowButtons />
      </header>
      <div className="side-search">
        {searchBox}
        <div className="covers">
          <button className="any" aria-pressed={!root} onClick={() => filter({ rootId: null })}>All</button>
          {info.roots.map((r) => <button key={r.id} aria-pressed={r.id === q.rootId} title={folderName(r)} aria-label={folderName(r)} onClick={() => filter({ rootId: r.id })}><Pic cover={r.cover} /></button>)}
        </div>
        <div className="kinds">
          {KINDS.map(([k, name]) => <button key={k} aria-pressed={q.kind === k} onClick={() => filter({ kind: q.kind === k ? null : k, min: null, max: null, sort: "name", desc: false })}>{name}</button>)}
        </div>
      </div>
      <main><div className="scroll">{results}</div></main>
      {(chosen.length > 0 || selected) && (
        <div className="side-foot">
          {chosen.length > 0 ? <>
            <div><b>{chosen.length} selected</b><small>{full(chosen.reduce((n, a) => n + (a.triangles ?? 0), 0))} triangles</small></div>
            <button className="icon" onClick={() => setPicks(new Map())} aria-label="Clear selection"><Icon name="close" /></button>
            <button className="primary" onClick={() => sendToBlender(chosen, say)}>Send all</button>
          </> : <>
            <Pic cover={selected!.thumb ? selected! : null} />
            <div><b>{selected!.name}</b><small>{headline(selected!)}</small></div>
            {selected!.kind !== "audio" && <button className="primary" title="Send to Blender" onClick={() => sendToBlender([selected!], say)}>Send</button>}
          </>}
        </div>
      )}
      {overlays}
    </div>
  );

  return (
    <div className={"app" + (selected ? " with-detail" : "")} style={{ "--z": size + "px" } as React.CSSProperties}>
      <header className="top" data-tauri-drag-region>
        <div className="brand" data-tauri-drag-region><Logo />Asset Library</div>
        {searchBox}
        <span className="grow" data-tauri-drag-region />
        <button className="tool" onClick={() => pick(false)} disabled={adding}><Icon name="plus" />Add files</button>
        <button className="tool" onClick={() => pick(true)} disabled={adding}><Icon name="plus" />Add folder</button>
        <button className="tool" onClick={() => sidekick(true)} title="A slim panel that stays above other apps"><Icon name="dock" />Sidekick</button>
        <button className="tool" onClick={() => setTheme(theme === "dark" ? "light" : "dark")} aria-label={theme === "dark" ? "Switch to light" : "Switch to dark"} title={theme === "dark" ? "Light theme" : "Dark theme"}><Icon name="sun" /></button>
        <WindowButtons />
      </header>

      <nav className="side" aria-label="Library">
        <section>
          <button className="nav" aria-pressed={!root && shelves} onClick={() => go({})}><Icon name="home" /><span>Home</span></button>
          {KINDS.map(([k, name]) => <button className="nav" key={k} aria-pressed={!root && q.kind === k} onClick={() => go({ kind: k })}><Icon name={k} /><span>{name}</span><small>{full(count(k))}</small></button>)}
          <button className="nav" aria-pressed={q.favorites} onClick={() => go({ favorites: true })}><Icon name="heart" /><span>Favorites</span><small>{full(info.favorites)}</small></button>
          {info.review > 0 && <button className="nav" aria-pressed={q.review} title="Styles Gemini wasn't sure about" onClick={() => go({ review: true })}><Icon name="review" /><span>Needs review</span><small>{full(info.review)}</small></button>}
          {info.previews > 0 && <button className="nav" aria-pressed={q.previews} title="Renders, sheets, animation frames and model textures, kept out of the lists above" onClick={() => go({ previews: true })}><Icon name="hidden" /><span>Hidden previews</span><small>{full(info.previews)}</small></button>}
        </section>
        {!empty && <section><h3>Projects</h3>
          {info.roots.map((r) => {
            const on = r.id === q.rootId;
            return (
              <div className="project" key={r.id}>
                <button className="nav" aria-expanded={on} aria-pressed={on && !q.kind} title={r.path} onClick={() => go({ rootId: r.id })}>
                  <Pic cover={r.cover} /><span>{folderName(r)}</span><small>{r.available ? full(r.count) : "Offline"}</small>
                </button>
                {on && <div className="subs">
                  {KINDS.map(([k, name]) => <button className="nav" key={k} disabled={!r.kinds[k]} aria-pressed={q.kind === k} onClick={() => go({ rootId: r.id, kind: k })}><Icon name={k} /><span>{name}</span><small>{full(r.kinds[k] ?? 0)}</small></button>)}
                </div>}
              </div>
            );
          })}
        </section>}
        <div className="side-end">
          <p role="status">{busy}</p>
          <button className="nav" onClick={() => setSettings(true)}><Icon name="settings" /><span>Settings</span></button>
        </div>
      </nav>

      <main>
        {empty ? (
          <div className="empty"><h1>Add a folder of assets</h1>
            <p>Add a folder of models, textures or sounds to browse it where it is, or drop files here to copy them into your managed library.</p>
            <button className="primary" onClick={() => pick(true)} disabled={adding}>Add folder</button></div>
        ) : (
          <div className="scroll" key={(root?.id ?? "") + (q.kind ?? "") + special + shelves}>
            {shelves && !root && <>
              <Shelf {...shelf} title="Favorites" count={info.favorites} query={{ ...start, favorites: true, limit: 18 }} onAll={() => go({ favorites: true })} />
              <Shelf {...shelf} big title="Recently changed" query={{ ...start, sort: "modified", desc: true, limit: 18 }} />
              {info.roots.map((r) => <Shelf {...shelf} key={r.id} title={folderName(r)} count={r.count} query={{ ...start, rootId: r.id, sort: "kind", limit: 18 }} onAll={() => go({ rootId: r.id })} />)}
            </>}
            {shelves && root && <>
              <header className="head">
                <ProjectName key={root.id} root={root} say={say} />
                <div className="right">
                  <button className="link" onClick={() => go({ rootId: root.id }, true)}>Show everything</button>
                  {!root.managed && <button className="link" onClick={() => remove(root)}>Remove from library</button>}
                </div>
              </header>
              {KINDS.map(([k, name]) => <Shelf {...shelf} key={k} title={name} count={root.kinds[k]} query={{ ...start, rootId: root.id, kind: k, limit: 18 }} onAll={() => go({ rootId: root.id, kind: k })} />)}
              {root.count === 0 && <div className="empty"><h1>{info.scanning ? "Looking for assets…" : "No assets found"}</h1><p>{root.available ? "This folder has no supported models, images or sounds." : "This folder can't be reached right now."}</p></div>}
            </>}
            {!shelves && <>
              <header className="head">
                <h1>{root && <button onClick={() => go({ rootId: root.id })}>{folderName(root)}</button>}{root && (q.kind || special) && <span className="slash">/</span>}{q.kind ? label(q.kind) : special || (root ? "" : filtered ? "Results" : "Everything")}</h1>
                <span className="n">{full(page.total)}</span>
                <div className="right">
                  {q.kind && <select aria-label="Filter by size" value={String(RANGES[q.kind].findIndex((r) => r[1] === q.min && r[2] === q.max))}
                    onChange={(e) => { const r = RANGES[q.kind!][Number(e.target.value)]; filter({ min: r?.[1] ?? null, max: r?.[2] ?? null }); }}>
                    <option value="-1">{q.kind === "audio" ? "Any length" : "Any size"}</option>{RANGES[q.kind].map((r, i) => <option key={r[0]} value={i}>{r[0]}</option>)}</select>}
                  {info.styles.length > 0 && <select aria-label="Filter by style" value={q.style ?? ""} onChange={(e) => filter({ style: e.target.value || null })}>
                    <option value="">Any style</option>{info.styles.map((s) => <option key={s.name} value={s.name}>{s.name} ({s.count})</option>)}</select>}
                  {info.tags.length > 0 && <select aria-label="Filter by tag" value={q.tag ?? ""} onChange={(e) => filter({ tag: e.target.value || null })}>
                    <option value="">Any tag</option>{info.tags.map((s) => <option key={s.name} value={s.name}>{s.name} ({s.count})</option>)}</select>}
                  <select aria-label="Sort by" value={q.sort} onChange={(e) => filter({ sort: e.target.value, desc: SORTS.find((s) => s[0] === e.target.value)![3] })}>
                    {SORTS.filter((s) => !s[2] || s[2] === q.kind).map((s) => <option key={s[0]} value={s[0]}>{s[1]}</option>)}</select>
                  <button className="icon" onClick={() => filter({ desc: !q.desc })} aria-label={q.desc ? "Descending, switch to ascending" : "Ascending, switch to descending"}><Icon name={q.desc ? "down" : "up"} /></button>
                  <input type="range" min={100} max={260} value={size} onChange={(e) => setSize(Number(e.target.value))} aria-label="Tile size" title="Tile size" />
                </div>
              </header>
              {results}
            </>}
          </div>
        )}
        {chosen.length > 0 && <Tray picks={chosen} onClear={() => setPicks(new Map())} say={say} />}
      </main>
      {selected && <Detail asset={selected} styles={info.styles} onClose={() => setSelected(null)} onPieces={setPieces} say={say} />}
      {overlays}
    </div>
  );
}

/** A project's title, which can be changed in place. The folder on disk keeps its name. */
function ProjectName({ root, say }: { root: Root; say: (m: string) => void }) {
  const [draft, setDraft] = useState<string | null>(null);
  const cancelled = useRef(false);
  if (draft === null) return <>
    <h1>{folderName(root)}</h1><span className="n">{full(root.count)}</span>
    <button className="link" onClick={() => { cancelled.current = false; setDraft(folderName(root)); }}>Rename</button>
  </>;
  const save = () => {
    setDraft(null);
    if (!cancelled.current && draft.trim() !== folderName(root)) api.renameRoot(root.id, draft).catch((e) => say(String(e)));
  };
  return <input className="rename" autoFocus aria-label="Project name" value={draft} maxLength={80} onFocus={(e) => e.target.select()} onChange={(e) => setDraft(e.target.value)} onBlur={save}
    onKeyDown={(e) => {
      if (e.key === "Escape") { e.stopPropagation(); cancelled.current = true; }
      if (e.key === "Enter" || e.key === "Escape") e.currentTarget.blur();
    }} />;
}
