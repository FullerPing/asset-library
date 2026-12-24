import { convertFileSrc } from "@tauri-apps/api/core";
import * as THREE from "three";
import { DRACOLoader } from "three/examples/jsm/loaders/DRACOLoader.js";
import { FBXLoader } from "three/examples/jsm/loaders/FBXLoader.js";
import { GLTFLoader } from "three/examples/jsm/loaders/GLTFLoader.js";
import { MTLLoader } from "three/examples/jsm/loaders/MTLLoader.js";
import { OBJLoader } from "three/examples/jsm/loaders/OBJLoader.js";
import { TGALoader } from "three/examples/jsm/loaders/TGALoader.js";
import { RoomEnvironment } from "three/examples/jsm/environments/RoomEnvironment.js";
import { MeshoptDecoder } from "three/examples/jsm/libs/meshopt_decoder.module.js";
import { EXRLoader } from "three/examples/jsm/loaders/EXRLoader.js";
import { GLTFExporter } from "three/examples/jsm/exporters/GLTFExporter.js";
import { api, cacheFile, type Asset, type MapFile } from "./api";
import type { Unit } from "./split";

export interface Loaded { object: THREE.Object3D; clips: THREE.AnimationClip[]; toMeters: number | null }
export interface Model extends Loaded {
  units: Unit[];
  /** A copy holding only these objects, with its own materials. */
  pick(keys: string[]): THREE.Group;
  free(): void;
}
const nodeNames = new WeakMap<THREE.Object3D, string>();

const draco = new DRACOLoader().setDecoderPath("/draco/");
const LOCAL = "lib://";

/** Loads a model plus the textures that sit beside it, and waits until those are ready. */
async function loadFile(a: Asset): Promise<Loaded> {
  const src = a.modelSrc ?? a.source ?? a.path;
  const ext = a.modelSrc ? "glb" : a.ext;
  if (a.size > 600 * 1048576) throw new Error("This model is too large to preview");
  const dir = src.slice(0, src.lastIndexOf("\\") + 1);
  const manager = new THREE.LoadingManager();
  manager.setURLModifier((url) => {
    if (!url.startsWith(LOCAL)) return url;
    let rel = url.slice(LOCAL.length);
    try { rel = decodeURIComponent(rel); } catch { /* a plain name with a percent sign */ }
    return convertFileSrc(dir + rel.replace(/\//g, "\\").replace(/^(\.\\)+/, ""));
  });
  manager.addHandler(/\.tga$/i, new TGALoader(manager));
  let idle = true;
  manager.onStart = () => { idle = false; };
  manager.onLoad = () => { idle = true; };

  const res = await fetch(convertFileSrc(src));
  if (!res.ok) throw new Error("The file couldn't be opened");
  const data = await res.arrayBuffer();
  let out: Loaded;
  if (ext === "glb" || ext === "gltf") {
    const loader = new GLTFLoader(manager).setDRACOLoader(draco).setMeshoptDecoder(MeshoptDecoder);
    const g = await loader.parseAsync(data, LOCAL).catch((e) => {
      throw e instanceof SyntaxError ? new Error("This file is damaged or isn't really a " + ext.toUpperCase() + " file") : e;
    });
    for (const [o, ref] of g.parser.associations as Map<unknown, { nodes?: number }>) {
      if (o instanceof THREE.Object3D && ref?.nodes !== undefined) nodeNames.set(o, g.parser.json.nodes[ref.nodes].name ?? "Object");
    }
    out = { object: g.scene, clips: g.animations, toMeters: 1 };
  } else if (ext === "fbx") {
    const object = new FBXLoader(manager).parse(data, LOCAL);
    out = { object, clips: object.animations, toMeters: (object.userData.unitScaleFactor ?? 1) / 100 };
  } else {
    const text = new TextDecoder().decode(data);
    const loader = new OBJLoader(manager);
    const lib = /^mtllib\s+(.+?)\s*$/m.exec(text.slice(0, 65536))?.[1];
    if (lib) {
      const mtl = await fetch(convertFileSrc(dir + lib.replace(/\//g, "\\"))).catch(() => null);
      if (mtl?.ok) {
        const set = new MTLLoader(manager).parse(await mtl.text(), LOCAL);
        set.preload();
        loader.setMaterials(set);
      }
    }
    out = { object: loader.parse(text), clips: [], toMeters: null };
  }
  for (let i = 0; !idle && i < 100; i++) await new Promise((r) => setTimeout(r, 50));
  if (ext === "fbx" || ext === "obj") modernize(out.object);
  dropMissing(out.object);
  return out;
}

/** FBX and OBJ use old-style materials that ignore the studio light and look too dark, so swap them. */
function modernize(object: THREE.Object3D) {
  const done = new Map<THREE.Material, THREE.Material>();
  const swap = (old: THREE.Material) => {
    if (!(old instanceof THREE.MeshPhongMaterial || old instanceof THREE.MeshLambertMaterial)) return old;
    let m = done.get(old);
    if (!m) {
      const { name, color, map, normalMap, normalScale, bumpMap, bumpScale, aoMap, alphaMap, emissive, emissiveMap, emissiveIntensity, opacity, transparent, alphaTest, side, vertexColors, flatShading } = old;
      m = new THREE.MeshStandardMaterial({ name, color, map, normalMap, normalScale, bumpMap, bumpScale, aoMap, alphaMap, emissive, emissiveMap, emissiveIntensity, opacity, transparent, alphaTest, side, vertexColors, flatShading, roughness: 0.7 });
      // Only trust maps named for what they hold: other programs store glossiness, the opposite, in this slot.
      const extra = old.userData as { ShininessExponent?: THREE.Texture; ReflectionFactor?: THREE.Texture };
      const std = m as THREE.MeshStandardMaterial;
      if (extra.ShininessExponent && /rough/i.test(extra.ShininessExponent.name)) { std.roughnessMap = extra.ShininessExponent; std.roughness = 1; }
      if (extra.ReflectionFactor && /metal/i.test(extra.ReflectionFactor.name)) { std.metalnessMap = extra.ReflectionFactor; std.metalness = 1; }
      done.set(old, m);
      old.dispose();
    }
    return m;
  };
  object.traverse((o) => {
    const m = o as THREE.Mesh;
    if (m.isMesh) m.material = Array.isArray(m.material) ? m.material.map(swap) : swap(m.material);
  });
}

/** Textures that failed to load would draw as black, so take them off. */
function dropMissing(object: THREE.Object3D) {
  object.traverse((o) => {
    const m = o as THREE.Mesh;
    if (!m.isMesh) return;
    for (const mat of materialsOf(m)) {
      for (const [k, v] of Object.entries(mat)) {
        if (v instanceof THREE.Texture && !(v.image as { width?: number } | null)?.width) (mat as unknown as Record<string, unknown>)[k] = null;
      }
    }
  });
}

const materialsOf = (m: THREE.Mesh) => (Array.isArray(m.material) ? m.material : [m.material]);
const texturesOf = (m: THREE.Material) => Object.values(m).filter((v): v is THREE.Texture => v instanceof THREE.Texture);

function dispose(object: THREE.Object3D) {
  object.traverse((o) => {
    const m = o as THREE.Mesh;
    if (!m.geometry) return;
    m.geometry.dispose();
    for (const mat of materialsOf(m)) { texturesOf(mat).forEach((t) => t.dispose()); mat.dispose(); }
  });
}

/** Lists the named objects in a file. Several meshes can make up one object. */
function listUnits(object: THREE.Object3D) {
  object.updateMatrixWorld(true);
  const owners = new Map<THREE.Object3D, { unit: Unit; meshes: THREE.Mesh[] }>();
  const used = new Map<string, number>();
  object.traverse((o) => {
    const m = o as THREE.Mesh;
    if (!m.isMesh || !m.geometry.attributes.position) return;
    let owner: THREE.Object3D | null = m;
    while (owner && !nodeNames.has(owner)) owner = owner.parent;
    owner ??= m;
    let entry = owners.get(owner);
    if (!entry) {
      const name = nodeNames.get(owner) || (m.userData.originalName as string) || m.name || "Object";
      const n = (used.get(name) ?? 0) + 1;
      used.set(name, n);
      entry = { unit: { key: n > 1 ? name + "~" + n : name, name, materials: [], box: [] }, meshes: [] };
      owners.set(owner, entry);
    }
    entry.meshes.push(m);
    for (const mat of materialsOf(m)) if (!entry.unit.materials.includes(mat.name)) entry.unit.materials.push(mat.name);
  });
  for (const { unit, meshes } of owners.values()) {
    const box = new THREE.Box3();
    for (const m of meshes) {
      m.geometry.computeBoundingBox();
      box.union(m.geometry.boundingBox!.clone().applyMatrix4(m.matrixWorld));
    }
    unit.box = [...box.min.toArray(), ...box.max.toArray()];
  }
  return [...owners.values()];
}

/** Opens a model file and keeps it ready for picking pieces out of it. */
export async function openModel(a: Asset): Promise<Model> {
  const file = await loadFile(a);
  const list = listUnits(file.object);
  const copies: THREE.Material[] = [];
  return {
    ...file,
    units: list.map((l) => l.unit),
    pick(keys) {
      const want = new Set(keys), group = new THREE.Group(), own = new Map<THREE.Material, THREE.Material>();
      const copy = (m: THREE.Material) => {
        if (!own.has(m)) { const c = m.clone(); own.set(m, c); copies.push(c); }
        return own.get(m)!;
      };
      for (const { unit, meshes } of list) {
        if (!want.has(unit.key)) continue;
        for (const m of meshes) {
          const c = m.clone(false) as THREE.Mesh;
          c.material = Array.isArray(m.material) ? m.material.map(copy) : copy(m.material);
          c.matrixAutoUpdate = false;
          c.matrix.copy(m.matrixWorld);
          c.matrixWorldNeedsUpdate = true;
          group.add(c);
        }
      }
      return group;
    },
    free() {
      setMaps(file.object, new Set());
      dispose(file.object);
      for (const c of copies) { texturesOf(c).forEach((t) => t.dispose()); c.dispose(); }
    },
  };
}

export type MapName = "color" | "normal" | "rough" | "metal" | "ao" | "height" | "emissive" | "opacity";
const SLOTS: [MapName, string, string][] = [
  ["color", "map", "Color"], ["normal", "normalMap", "Normal"], ["rough", "roughnessMap", "Roughness"], ["metal", "metalnessMap", "Metal"],
  ["ao", "aoMap", "Shadows (AO)"], ["height", "bumpMap", "Height"], ["emissive", "emissiveMap", "Glow"], ["opacity", "alphaMap", "Opacity"],
];
export const mapLabel = (n: MapName) => SLOTS.find((s) => s[0] === n)![2];
type Slotted = THREE.MeshStandardMaterial & Record<string, unknown>;

async function loadTexture(f: MapFile): Promise<THREE.Texture | null> {
  const ext = f.path.split(".").pop()!.toLowerCase();
  const tif = ext.startsWith("tif");
  const loader = ext === "tga" ? new TGALoader() : ext === "exr" ? new EXRLoader() : new THREE.TextureLoader();
  const t = await loader.loadAsync(convertFileSrc(tif ? cacheFile(f.id + "-large.png") : f.path)).catch(() => null);
  if (!t) return null;
  t.wrapS = t.wrapT = THREE.RepeatWrapping;
  t.anisotropy = 8;
  if (f.kind === "color" || f.kind === "emissive") t.colorSpace = ext === "exr" ? THREE.LinearSRGBColorSpace : THREE.SRGBColorSpace;
  return t;
}

/** Puts texture files on every material that has UVs and doesn't already have that kind of map. */
export async function applyMaps(object: THREE.Object3D, files: MapFile[]) {
  const targets = new Set<Slotted>();
  object.traverse((o) => {
    const m = o as THREE.Mesh;
    if (m.isMesh && m.geometry.attributes.uv) for (const mat of materialsOf(m)) if ((mat as Slotted).isMeshStandardMaterial) targets.add(mat as Slotted);
  });
  if (!targets.size) return;
  const loaded = await Promise.all(files.map(async (f) => [f.kind, await loadTexture(f)] as const));
  for (const mat of targets) {
    const put = (slot: string, t: THREE.Texture) => { if (mat[slot]) return false; (mat as Record<string, unknown>)[slot] = t; return true; };
    for (const [kind, t] of loaded) {
      if (!t) continue;
      if (kind === "color" && put("map", t)) mat.color.set(0xffffff);
      if (kind === "normal") put("normalMap", t);
      if (kind === "normaldx" && put("normalMap", t)) mat.normalScale.y *= -1;
      if ((kind === "rough" || kind === "arm") && put("roughnessMap", t)) mat.roughness = 1;
      if ((kind === "metal" || kind === "arm") && put("metalnessMap", t)) mat.metalness = 1;
      if (kind === "ao" || kind === "arm") put("aoMap", t);
      if (kind === "height" && !mat.normalMap && !loaded.some((l) => l[0].startsWith("normal"))) put("bumpMap", t);
      if (kind === "emissive" && put("emissiveMap", t)) mat.emissive.set(0xffffff);
      if (kind === "opacity" && put("alphaMap", t)) mat.transparent = true;
    }
    mat.needsUpdate = true;
  }
}

interface Original { slots: Record<string, unknown>; color: THREE.Color; roughness: number; metalness: number; glow: number }
const originals = new WeakMap<THREE.Material, Original>();
const standard = (object: THREE.Object3D) => {
  const out = new Set<Slotted>();
  object.traverse((o) => { const m = o as THREE.Mesh; if (m.isMesh) for (const x of materialsOf(m)) if ((x as Slotted).isMeshStandardMaterial) out.add(x as Slotted); });
  return out;
};
export function mapsIn(object: THREE.Object3D): MapName[] {
  const mats = [...standard(object)];
  return SLOTS.filter(([, slot]) => mats.some((m) => originals.get(m)?.slots[slot] ?? m[slot])).map((s) => s[0]);
}
/** Shows the model without the given maps. An empty set puts everything back. */
export function setMaps(object: THREE.Object3D, off: Set<MapName>) {
  for (const m of standard(object)) {
    let o = originals.get(m);
    if (!o) {
      if (!off.size) continue;
      o = { slots: Object.fromEntries(SLOTS.map(([, s]) => [s, m[s]])), color: m.color.clone(), roughness: m.roughness, metalness: m.metalness, glow: m.emissiveIntensity };
      originals.set(m, o);
    }
    for (const [name, slot] of SLOTS) (m as Record<string, unknown>)[slot] = off.has(name) ? null : o.slots[slot];
    const hidden = (n: MapName, slot: string) => off.has(n) && !!o.slots[slot];
    if (hidden("color", "map")) m.color.set(0xc4c4c4); else m.color.copy(o.color);
    m.roughness = hidden("rough", "roughnessMap") ? 0.6 : o.roughness;
    m.metalness = hidden("metal", "metalnessMap") ? 0 : o.metalness;
    m.emissiveIntensity = hidden("emissive", "emissiveMap") ? 0 : o.glow;
    m.needsUpdate = true;
  }
}

const FLAT = "flat-texture";
/** A ball or a flat tile wearing all of a material's maps. */
export async function openMaterial(a: Asset, flat = false): Promise<Loaded & { free(): void }> {
  const geometry = flat ? new THREE.BoxGeometry(2, 2, 0.02) : new THREE.SphereGeometry(1, 96, 64);
  if (!flat) { const uv = geometry.attributes.uv; for (let i = 0; i < uv.count; i++) uv.setX(i, uv.getX(i) * 2); }
  const object = new THREE.Mesh(geometry, new THREE.MeshStandardMaterial({ roughness: 0.8, metalness: 0 }));
  if (flat) object.name = FLAT;
  await applyMaps(object, await api.maps(a.id));
  if (!mapsIn(object).length) throw new Error("None of these texture files could be opened");
  return { object, clips: [], toMeters: null, free: () => { setMaps(object, new Set()); dispose(object); } };
}

/** Opens anything with a 3D preview: a model, one piece of a model, or a material. */
export async function openAsset(a: Asset, flat = false): Promise<Loaded & { free(): void; pick?: Model["pick"] }> {
  if (a.kind === "material") return openMaterial(a, flat);
  const model = await openModel(a);
  try {
    const object = a.pieceKeys ? model.pick(JSON.parse(a.pieceKeys)) : model.object;
    await applyMaps(object, await api.maps(a.id));
    return { object, clips: a.pieceKeys ? [] : model.clips, toMeters: model.toMeters, free: model.free, pick: model.pick };
  } catch (e) { model.free(); throw e; }
}

/** Returns the piece as its own .glb on disk, centred and standing on the ground. Makes it if needed. */
export async function pieceFile(a: Asset): Promise<string> {
  const ready = await api.pieceFile(a.id);
  if (ready) return ready;
  const m = await openAsset(a);
  try {
    const root = new THREE.Group();
    root.name = a.name;
    root.add(m.object);
    root.scale.setScalar(m.toMeters ?? 1);
    root.updateMatrixWorld(true);
    const box = new THREE.Box3().setFromObject(root, true), c = box.getCenter(new THREE.Vector3());
    root.position.set(-c.x, -box.min.y, -c.z);
    const data = (await new GLTFExporter().parseAsync(root, { binary: true })) as ArrayBuffer;
    return await api.savePieceFile(a.id, new Uint8Array(data));
  } finally { m.free(); }
}

/** Counts distinct positions, because loaders split vertices at seams and hard edges. */
function countVertices(pos: THREE.BufferAttribute | THREE.InterleavedBufferAttribute): number {
  let cap = 16;
  while (cap < pos.count * 2) cap *= 2;
  const table = new Int32Array(cap).fill(-1);
  const p = new Float32Array(pos.count * 3);
  const bits = new Int32Array(p.buffer);
  let n = 0;
  for (let i = 0; i < pos.count; i++) {
    const k = i * 3;
    p[k] = pos.getX(i) + 0; p[k + 1] = pos.getY(i) + 0; p[k + 2] = pos.getZ(i) + 0;
    let h = Math.imul(bits[k], 73856093) ^ Math.imul(bits[k + 1], 19349663) ^ Math.imul(bits[k + 2], 83492791);
    h = (h ^ (h >>> 15)) & (cap - 1);
    for (;;) {
      const j = table[h];
      if (j < 0) { table[h] = i; n++; break; }
      if (p[j * 3] === p[k] && p[j * 3 + 1] === p[k + 1] && p[j * 3 + 2] === p[k + 2]) break;
      h = (h + 1) & (cap - 1);
    }
  }
  return n;
}

export function measure({ object, clips, toMeters }: Loaded) {
  let triangles = 0, vertices = 0, maxTexture = 0, rigged = false;
  const materials = new Set<string>(), textures = new Set<string>(), counted = new Map<string, number>();
  object.updateMatrixWorld(true);
  object.traverse((o) => {
    const m = o as THREE.SkinnedMesh;
    if (!m.isMesh || !m.geometry.attributes.position) return;
    const g = m.geometry, copies = (o as THREE.InstancedMesh).isInstancedMesh ? (o as THREE.InstancedMesh).count : 1;
    triangles += Math.floor((g.index ? g.index.count : g.attributes.position.count) / 3) * copies;
    if (!counted.has(g.uuid)) counted.set(g.uuid, countVertices(g.attributes.position));
    vertices += counted.get(g.uuid)! * copies;
    rigged ||= !!m.isSkinnedMesh;
    for (const mat of materialsOf(m)) {
      materials.add(mat.uuid);
      for (const t of texturesOf(mat)) {
        const img = t.image as { width?: number; height?: number } | undefined;
        if (!img?.width) continue;
        textures.add(t.name || t.source.uuid);
        maxTexture = Math.max(maxTexture, img.width, img.height ?? 0);
      }
    }
  });
  const size = new THREE.Box3().setFromObject(object, true).getSize(new THREE.Vector3());
  const k = toMeters ?? 1;
  const dims = [size.x, size.y, size.z].map((v) => (Number.isFinite(v) ? v * k : 0));
  return { triangles, vertices, dims, unit: toMeters === null ? "" : "m", materials: materials.size, textures: textures.size, maxTexture, rigged, animated: clips.length > 0 };
}

/** A renderer with neutral studio light. Models are scaled to a fixed size so any unit works. */
export function createStage(canvas?: HTMLCanvasElement) {
  const renderer = new THREE.WebGLRenderer({ canvas, antialias: true, alpha: true, preserveDrawingBuffer: !canvas });
  renderer.toneMapping = THREE.NeutralToneMapping;
  const scene = new THREE.Scene();
  const pmrem = new THREE.PMREMGenerator(renderer);
  const env = pmrem.fromScene(new RoomEnvironment(), 0.04);
  scene.environment = env.texture;
  scene.environmentIntensity = 0.32;
  const key = new THREE.DirectionalLight(0xffffff, 1.5);
  key.position.set(2, 4, 3);
  scene.add(key, new THREE.HemisphereLight(0xffffff, 0x8a8d92, 0.45));
  const camera = new THREE.PerspectiveCamera(32, 1, 0.01, 100);
  const holder = new THREE.Group();
  scene.add(holder);
  return {
    renderer, scene, camera, holder,
    show(object: THREE.Object3D) {
      holder.clear();
      holder.scale.setScalar(1);
      holder.position.set(0, 0, 0);
      holder.add(object);
      holder.updateMatrixWorld(true); // drop the previous model's scale before measuring
      const sphere = new THREE.Box3().setFromObject(object, true).getBoundingSphere(new THREE.Sphere());
      // A box around a ball is much larger than the ball, which would make material previews tiny.
      if ((object as THREE.Mesh).geometry instanceof THREE.SphereGeometry) sphere.radius = 1;
      if (!(sphere.radius > 0) || !Number.isFinite(sphere.radius)) throw new Error("There is nothing visible in this file");
      const k = 1 / sphere.radius;
      holder.scale.setScalar(k);
      holder.position.copy(sphere.center).multiplyScalar(-k);
      // A flat texture is seen straight on and fills the view.
      if (object.name === FLAT) camera.position.set(0, 0, 2.6);
      else camera.position.set(0.62, 0.42, 0.8).normalize().multiplyScalar(3.75);
      camera.lookAt(0, 0, 0);
    },
    destroy() { env.dispose(); pmrem.dispose(); renderer.dispose(); renderer.forceContextLoss(); },
  };
}
