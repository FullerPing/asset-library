import { api, setCacheDir, type Asset } from "./api";
import { applyMaps, createStage, measure, openMaterial, openModel, type Loaded } from "./model";
import { reapply, suggest, type Piece } from "./split";

type Stage = ReturnType<typeof createStage>;
function shoot(stage: Stage, l: Loaded) {
  const stats = measure(l);
  stage.show(l.object);
  stage.renderer.render(stage.scene, stage.camera);
  // A graphics reset leaves a blank canvas, which must not be saved as the preview.
  if (stage.renderer.getContext().isContextLost()) throw new Error("The graphics driver restarted");
  const png = stage.renderer.domElement.toDataURL("image/png").split(",")[1];
  stage.holder.clear();
  return { png, stats };
}
const breathe = () => new Promise((r) => setTimeout(r, 15));

async function drawMaterial(stage: Stage, a: Asset) {
  const m = await openMaterial(a, true);
  try {
    const { png, stats } = shoot(stage, m);
    const maps = await api.maps(a.id);
    await api.finishModel(a.id, a.mtime, png, { ...stats, triangles: 0, vertices: 0, textures: maps.length }, null);
  } finally { m.free(); }
}

async function drawModel(stage: Stage, a: Asset) {
  const m = await openModel(a);
  try {
    // Decide on the pieces first, because textures put on the whole file must not leak into them.
    const info = await api.splitInfo(a.id);
    const rigged = measure(m).rigged || m.clips.length > 0;
    const guess = rigged ? { pieces: [], sure: false } : suggest(m.units, a.name);
    let plan: Piece[] = guess.pieces;
    let state: string | null = plan.length > 1 ? (guess.sure ? "auto" : "offer") : null;
    if (info.state === "user") { state = "user"; plan = reapply(m.units, JSON.parse(info.plan), a.name); }
    if (info.state === "whole") state = "whole";
    const pieces = [];
    if (state === "auto" || state === "user") {
      for (const p of plan) {
        const object = m.pick(p.keys);
        await applyMaps(object, await api.maps(a.id, p.name));
        pieces.push({ ...p, ...shoot(stage, { object, clips: [], toMeters: m.toMeters }) });
        await breathe();
      }
    }
    await applyMaps(m.object, await api.maps(a.id));
    const { png, stats } = shoot(stage, m);
    await api.finishModel(a.id, a.mtime, png, stats, { state, units: JSON.stringify(m.units), plan: JSON.stringify(plan), from: info.state === "user" ? info.plan : null, pieces });
  } finally { m.free(); }
}

/** Draws waiting 3D models and materials one by one in the background, for as long as the app runs. */
export async function startThumbnailer() {
  setCacheDir((await api.overview()).cacheDir);
  let stage: Stage | null = null;
  for (;;) {
    // Without 3D graphics, files stay queued instead of each being marked as broken.
    try { stage ??= createStage(); } catch {
      await new Promise((r) => setTimeout(r, 10000));
      continue;
    }
    const a = await api.nextModel().catch(() => null);
    if (!a) {
      await new Promise((r) => setTimeout(r, 1200));
      continue;
    }
    try {
      stage.renderer.setSize(400, 400, false);
      await (a.kind === "material" ? drawMaterial(stage, a) : drawModel(stage, a));
    } catch (e) {
      stage.holder.clear();
      if (stage.renderer.getContext().isContextLost()) {
        // Start over with a new renderer. The file is still queued.
        stage.renderer.dispose();
        stage = null;
      } else await api.failModel(a.id, e instanceof Error ? e.message : String(e)).catch(() => {});
    }
    await breathe();
  }
}
