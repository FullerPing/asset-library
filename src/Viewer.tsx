import { useEffect, useRef, useState } from "react";
import * as THREE from "three";
import { OrbitControls } from "three/examples/jsm/controls/OrbitControls.js";
import type { Asset } from "./api";
import { createStage, mapLabel, mapsIn, openAsset, setMaps, type MapName } from "./model";

/** A turnable 3D preview with switches for each texture map. keys narrows it to some objects of the file. */
export function Viewer({ asset, keys }: { asset: Asset; keys?: string[] }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const [wire, setWire] = useState(false);
  const [moving, setMoving] = useState(true);
  const [flat, setFlat] = useState(asset.kind === "material");
  const [note, setNote] = useState("Loading preview…");
  const [maps, setMapList] = useState<MapName[]>([]);
  const [off, setOff] = useState<Set<MapName>>(new Set());
  const live = useRef({ wire, moving, off, keys });
  live.current = { wire, moving, off, keys };
  const refresh = useRef<(() => void) | null>(null);
  const wanted = keys?.join("\n");

  useEffect(() => {
    const el = canvas.current!;
    let stage: ReturnType<typeof createStage>;
    // An error thrown here would take the whole app down, not just the preview.
    try { stage = createStage(el); } catch { setNote("The 3D preview couldn't start. Close this asset and open it again."); return; }
    stage.renderer.setPixelRatio(Math.min(devicePixelRatio, 2));
    const controls = new OrbitControls(stage.camera, el);
    controls.enableDamping = true;
    controls.minDistance = 0.3;
    controls.maxDistance = 14;
    let opened: Awaited<ReturnType<typeof openAsset>> | null = null, shown: THREE.Object3D | null = null;
    let mixer: THREE.AnimationMixer | null = null, stopped = false;
    const clock = new THREE.Clock();
    const size = new ResizeObserver(() => {
      stage.renderer.setSize(el.clientWidth, el.clientHeight, false);
      stage.camera.aspect = el.clientWidth / Math.max(1, el.clientHeight);
      stage.camera.updateProjectionMatrix();
    });
    size.observe(el);
    let last = "";
    refresh.current = () => {
      if (!opened) return;
      const k = live.current.keys;
      const id = k?.join("\n") ?? "all";
      if (id !== last) {
        last = id;
        shown = k && opened.pick ? opened.pick(k) : opened.object;
        if (k?.length === 0) { stage.holder.clear(); shown = null; setMapList([]); return; }
        stage.show(shown);
        setMapList(mapsIn(shown));
      }
      if (!shown) return;
      setMaps(shown, live.current.off);
      shown.traverse((o) => {
        const m = (o as THREE.Mesh).material;
        if (m) for (const x of Array.isArray(m) ? m : [m]) (x as THREE.MeshStandardMaterial).wireframe = live.current.wire;
      });
    };
    openAsset(asset, flat).then((l) => {
      if (stopped) return l.free();
      opened = l;
      refresh.current?.();
      if (l.clips.length) { mixer = new THREE.AnimationMixer(l.object); mixer.clipAction(l.clips[0]).play(); }
      setNote("");
    }).catch((e) => !stopped && setNote(e instanceof Error ? e.message : String(e)));
    stage.renderer.setAnimationLoop(() => {
      const dt = clock.getDelta();
      if (mixer && live.current.moving) mixer.update(dt);
      controls.update();
      stage.renderer.render(stage.scene, stage.camera);
    });
    return () => {
      stopped = true;
      refresh.current = null;
      stage.renderer.setAnimationLoop(null);
      size.disconnect();
      controls.dispose();
      if (shown) setMaps(shown, new Set());
      opened?.free();
      stage.destroy();
    };
  }, [asset.id, asset.mtime, asset.pieceKeys, flat]);
  useEffect(() => { try { refresh.current?.(); } catch (e) { setNote(e instanceof Error ? e.message : String(e)); } }, [wire, off, wanted]);

  const flip = (m: MapName) => { const n = new Set(off); if (!n.delete(m)) n.add(m); setOff(n); };
  return (
    <div className="viewer">
      <div className="stage">
        {/* Closing a stage ends its canvas for good, so each new stage gets a new one. */}
        <canvas key={[asset.id, asset.mtime, asset.pieceKeys, flat].join()} ref={canvas} aria-label={"3D preview of " + asset.name} />
        {note && <p className="stage-note">{note}</p>}
        <div className="stage-tools">
          {asset.animated && !keys && <button aria-pressed={moving} onClick={() => setMoving(!moving)}>Animate</button>}
          {asset.kind === "material" ? <button aria-pressed={flat} onClick={() => setFlat(!flat)}>Flat</button>
            : <button aria-pressed={wire} onClick={() => setWire(!wire)}>Wireframe</button>}
        </div>
      </div>
      {maps.length > 0 && <div className="maps" role="group" aria-label="Texture maps shown">
        {maps.map((m) => <button key={m} aria-pressed={!off.has(m)} onClick={() => flip(m)}>{mapLabel(m)}</button>)}
      </div>}
    </div>
  );
}
