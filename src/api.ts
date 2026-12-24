import { convertFileSrc, invoke } from "@tauri-apps/api/core";

export type Kind = "model" | "material" | "image" | "audio";
export interface Asset {
  id: number; path: string; name: string; ext: string; kind: Kind; size: number; mtime: number;
  status: "pending" | "ready" | "error"; error: string | null; style: string | null;
  modelSrc: string | null; thumb: number;
  parentId: number | null; pieceKeys: string | null; split: string | null; preview: boolean; source: string | null;
  width: number | null; height: number | null; alpha: boolean | null;
  triangles: number | null; vertices: number | null; dims: [number, number, number] | null; unit: string | null;
  materials: number | null; textures: number | null; maxTexture: number | null;
  rigged: boolean | null; animated: boolean | null;
  duration: number | null; sampleRate: number | null; channels: number | null; peaks: string | null;
  hue: number | null; sat: number | null; favorite: boolean; styleHint: string | null;
  tags: string[];
}
export interface Count { name: string; count: number }
export interface MapFile { id: number; path: string; kind: string; width: number | null; height: number | null }
export interface SplitInfo { id: number; name: string; state: string | null; units: string; plan: string }
export interface Cover { id: number; thumb: number; hue: number | null; sat: number | null }
export interface Root { id: number; path: string; managed: boolean; name: string | null; count: number; available: boolean; aiSkip: boolean; kinds: Partial<Record<Kind, number>>; cover: Cover | null }
export interface BlenderWindow { id: number; name: string; detail: string }
export interface SentItem { name: string; kind: Kind; files: { path: string; kind: string; alpha?: boolean }[] }
export interface Overview {
  kinds: Count[]; styles: Count[]; tags: Count[]; roots: Root[]; previews: number; favorites: number; review: number; pending: number; scanning: boolean;
  managedDir: string; blender: string | null; blenderLinked: boolean; ai: { on: boolean; hasKey: boolean; left: number; note: string }; cacheDir: string;
}
export interface Query {
  text: string; kind: Kind | null; rootId: number | null; style: string | null; tag: string | null; previews: boolean; favorites: boolean; review: boolean;
  min: number | null; max: number | null; sort: string; desc: boolean; offset: number; limit: number;
}

export const api = {
  overview: () => invoke<Overview>("overview"),
  query: (q: Query) => invoke<{ total: number; items: Asset[] }>("query_assets", { q }),
  get: (id: number) => invoke<Asset>("get_asset", { id }),
  add: (paths: string[], copy: boolean) => invoke<void>("add_paths", { paths, copy }),
  removeRoot: (id: number) => invoke<void>("remove_root", { id }),
  renameRoot: (id: number, name: string) => invoke<void>("rename_root", { id, name }),
  rescan: () => invoke<void>("rescan"),
  saveLibrary: (managedDir: string) => invoke<void>("save_library", { managedDir }),
  setTags: (id: number, tags: string[]) => invoke<void>("set_tags", { id, tags }),
  setStyle: (id: number, style: string) => invoke<void>("set_style", { id, style }),
  addTags: (ids: number[], tags: string[]) => invoke<void>("add_tags", { ids, tags }),
  setFavorite: (ids: number[], on: boolean) => invoke<void>("set_favorite", { ids, on }),
  blenders: () => invoke<{ open: BlenderWindow[]; unlinked: number; linking: boolean }>("blender_windows"),
  send: (items: SentItem[], target: number | null) => invoke<boolean>("send_to_blender", { items, target }),
  linkBlender: (on: boolean) => invoke<void>("link_blender", { on }),
  saveAi: (on: boolean, key: string | null, skip: number[]) => invoke<void>("save_ai", { on, key, skip }),
  setPreview: (id: number, preview: boolean) => invoke<void>("set_preview", { id, preview }),
  retry: (id: number) => invoke<void>("retry", { id }),
  reveal: (id: number) => invoke<void>("reveal", { id }),
  dragFiles: (id: number) => invoke<string[]>("drag_files", { id }),
  nextModel: () => invoke<Asset | null>("next_model"),
  finishModel: (id: number, mtime: number, png: string, stats: object, split: object | null) => invoke<void>("finish_model", { id, mtime, png, stats, split }),
  splitInfo: (id: number) => invoke<SplitInfo>("split_info", { id }),
  arrange: (id: number, plan: string | null) => invoke<void>("arrange_pieces", { id, plan }),
  maps: (id: number, name?: string) => invoke<MapFile[]>("get_maps", { id, name }),
  pieceFile: (id: number) => invoke<string | null>("piece_file", { id }),
  savePieceFile: (id: number, data: Uint8Array) => invoke<string>("save_piece_file", data, { headers: { id: String(id) } }),
  exportPiece: (id: number, dest: string) => invoke<void>("export_piece", { id, dest }),
  failModel: (id: number, message: string) => invoke<void>("fail_model", { id, message }),
};

let cacheDir = "";
export const setCacheDir = (d: string) => { cacheDir = d; };
export const cacheFile = (name: string) => cacheDir + "\\" + name;
export const thumbUrl = (a: { id: number; thumb: number }) => convertFileSrc(cacheFile(a.id + ".png")) + "?v=" + a.thumb;
export const fileOf = (a: Asset) => a.source ?? a.path;
export const imageUrl = (a: Asset) =>
  convertFileSrc(["tga", "tif", "tiff", "hdr", "exr"].includes(a.ext) ? cacheFile(a.id + "-large.png") : a.path) + "?v=" + a.mtime;

const num = new Intl.NumberFormat("en-US");
export const full = (n: number) => num.format(n);
export const short = (n: number) => (n < 1000 ? String(n) : n < 1e6 ? trim(n / 1e3) + "k" : trim(n / 1e6) + "M");
const trim = (n: number) => (n < 10 ? n.toFixed(1).replace(".0", "") : String(Math.floor(n)));
export const bytes = (n: number) =>
  n < 1024 ? n + " B" : n < 1048576 ? (n / 1024).toFixed(0) + " KB" : n < 1073741824 ? (n / 1048576).toFixed(1) + " MB" : (n / 1073741824).toFixed(2) + " GB";
export const time = (s: number) => {
  if (s < 10) return s.toFixed(1) + " s";
  const t = Math.round(s);
  return Math.floor(t / 60) + ":" + String(t % 60).padStart(2, "0");
};
export function headline(a: Asset): string {
  if (a.status === "pending") return "Reading…";
  if (a.status === "error") return "No preview";
  if (a.kind === "model") return short(a.triangles ?? 0) + " tris";
  if (a.kind === "material") return a.textures + " maps, " + a.maxTexture + " px";
  if (a.kind === "image") return a.width + " × " + a.height;
  return time(a.duration ?? 0);
}

export const KINDS: [Kind, string][] = [["model", "Models"], ["material", "Materials"], ["image", "Images"], ["audio", "Sounds"]];
/** Many projects call this folder "assets" or "art", so those are shown with the project's name. */
export const folderName = (r: { path: string; managed: boolean; name: string | null }) => {
  if (r.name) return r.name;
  if (r.managed) return "Managed library";
  const parts = r.path.split("\\").filter(Boolean);
  let end = parts.length - 1;
  while (end > 1 && /^(assets|art|src|ui|renderer)$/i.test(parts[end])) end--;
  return parts[end] ?? r.path;
};
/** The two numbers the stylesheet mixes a tile's colour from. */
export const tint = (a: { hue: number | null; sat: number | null }) => ({ "--h": Math.round(a.hue ?? 220), "--s": (a.sat ?? 0) < 0.03 ? 0.05 : Math.max(0.14, a.sat!) }) as React.CSSProperties;
