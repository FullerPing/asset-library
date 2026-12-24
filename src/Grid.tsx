import { memo, useEffect, useMemo, useRef, useState } from "react";
import { api, full, headline, thumbUrl, tint, type Asset, type Query } from "./api";
import { dragAsset } from "./drag";
import { Icon } from "./Icon";
import { player, usePlayer } from "./player";

export function Waveform({ asset, progress, onSeek }: { asset: Asset; progress: number; onSeek?: (at: number) => void }) {
  const peaks = useMemo<number[]>(() => (asset.peaks ? JSON.parse(asset.peaks) : []), [asset.peaks]);
  return (
    <svg className="wave" viewBox="0 0 240 100" preserveAspectRatio="none" aria-hidden="true"
      onClick={onSeek && ((e) => { const b = e.currentTarget.getBoundingClientRect(); onSeek((e.clientX - b.left) / b.width); })}>
      {peaks.map((p, i) => {
        const h = Math.max(2, p * 92);
        return <rect key={i} x={i * 2 + 0.3} y={50 - h / 2} width={1.4} height={h} className={i / peaks.length < progress ? "on" : ""} />;
      })}
    </svg>
  );
}

function AudioThumb({ asset }: { asset: Asset }) {
  const p = usePlayer(asset);
  return (
    <>
      <Waveform asset={asset} progress={p.progress} />
      <button className="play" aria-label={(p.playing ? "Pause " : "Play ") + asset.name}
        onClick={(e) => { e.stopPropagation(); player.toggle(asset); }}>
        <Icon name={p.playing ? "pause" : "play"} />
      </button>
    </>
  );
}

/** What every card needs from the app. It stays the same object, so cards only redraw when their asset changes. */
export interface Actions {
  select: (id: number) => void;
  /** Adds to or removes from the selection. range also takes everything since the last one picked. */
  pick: (a: Asset, range?: Asset[]) => void;
  favorite: (a: Asset) => void;
  group: (a: Asset) => Asset[];
  say: (m: string) => void;
}

export const Card = memo(function Card({ asset, selected, picked, act, list }: { asset: Asset; selected: boolean; picked: boolean; act: Actions; list?: React.RefObject<Asset[]> }) {
  return (
    <div className={"card " + asset.kind} style={tint(asset)} role="option" aria-selected={selected} tabIndex={0} data-id={asset.id}
      onClick={(e) => (e.shiftKey ? act.pick(asset, list?.current ?? [asset]) : e.ctrlKey ? act.pick(asset) : act.select(asset.id))}
      onKeyDown={(e) => {
        if (e.target !== e.currentTarget) return;
        if (e.key === "Enter") act.select(asset.id);
        if (e.key === " ") { e.preventDefault(); act.pick(asset); }
      }}
      {...dragAsset(asset, act.say, act.group)}>
      <div className={"tile" + (asset.alpha ? " clear" : "")}>
        {asset.kind === "audio" ? <AudioThumb asset={asset} />
          : asset.thumb ? <img src={thumbUrl(asset)} alt="" loading="lazy" draggable={false} />
          : <span className="blank">{asset.status === "error" ? "No preview" : asset.ext}</span>}
        <button className={"mark fav" + (asset.favorite ? " on" : "")} title="Favorite" aria-label={(asset.favorite ? "Remove " + asset.name + " from" : "Add " + asset.name + " to") + " favorites"}
          onClick={(e) => { e.stopPropagation(); act.favorite(asset); }}><Icon name="heart" /></button>
        <button className={"mark add" + (picked ? " on" : "")} title={picked ? "Remove from selection" : "Add to selection"} aria-label={(picked ? "Deselect " : "Select ") + asset.name}
          onClick={(e) => { e.stopPropagation(); act.pick(asset); }}><Icon name={picked ? "check" : "plus"} /></button>
      </div>
      <div className="cap"><b title={asset.name}>{asset.name}</b><i>{headline(asset)}</i></div>
    </div>
  );
});

export function Grid({ items, total, selected, picks, act, onMore }: {
  items: Asset[]; total: number; selected: number | null; picks: Map<number, Asset>; act: Actions; onMore: () => void;
}) {
  const end = useRef<HTMLDivElement>(null);
  const list = useRef(items);
  list.current = items;
  const more = useRef(onMore);
  more.current = onMore;
  useEffect(() => {
    const o = new IntersectionObserver((e) => { if (e[0].isIntersecting) more.current(); }, { root: end.current!.closest(".scroll"), rootMargin: "600px" });
    o.observe(end.current!);
    return () => o.disconnect();
  }, [items.length]);
  return (
    <>
      <div className="wall" role="listbox" aria-label="Assets" aria-multiselectable="true">
        {items.map((a) => <Card key={a.id} asset={a} selected={a.id === selected} picked={picks.has(a.id)} act={act} list={list} />)}
      </div>
      <div ref={end} className="end">{items.length < total ? "Loading more…" : ""}</div>
    </>
  );
}

/** One row of assets that scrolls sideways. It loads itself and disappears when it has nothing to show. */
export function Shelf({ title, count, query, tick, selected, picks, act, onAll, big }: {
  title: string; count?: number; query: Query; tick: number; selected: number | null; picks: Map<number, Asset>; act: Actions; onAll?: () => void; big?: boolean;
}) {
  const [items, setItems] = useState<Asset[] | null>(null);
  const row = useRef<HTMLDivElement>(null);
  const list = useRef<Asset[]>([]);
  list.current = items ?? [];
  const key = JSON.stringify(query);
  useEffect(() => {
    let live = true;
    api.query(query).then((p) => live && setItems(p.items)).catch(() => {});
    return () => { live = false; };
  }, [key, tick]);
  if (items && !items.length) return null;
  const slide = (d: number) => row.current?.scrollBy({ left: d * row.current.clientWidth * 0.8, behavior: "smooth" });
  return (
    <section className={"shelf" + (big ? " big" : "")}>
      <header>
        <h2>{title}</h2>{count !== undefined && <span className="n">{full(count)}</span>}
        <div className="right">
          {onAll && <button className="link" onClick={onAll}>Show all</button>}
          <button className="link arrow" onClick={() => slide(-1)} aria-label={"Scroll " + title + " left"}><Icon name="left" /></button>
          <button className="link arrow" onClick={() => slide(1)} aria-label={"Scroll " + title + " right"}><Icon name="right" /></button>
        </div>
      </header>
      <div className="row" ref={row} role="listbox" aria-label={title}>
        {items?.map((a) => <Card key={a.id} asset={a} selected={a.id === selected} picked={picks.has(a.id)} act={act} list={list} />)}
      </div>
    </section>
  );
}
