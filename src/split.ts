/** Works out which objects in a file belong together, from their names. */
export interface Unit { key: string; name: string; materials: string[]; box: number[] }
export interface Piece { name: string; keys: string[]; tags: string[] }

const MATERIAL_WORDS = new Set("steel wood glass concrete metal brass fabric rubber plastic leather stone gold copper iron brick marble chrome".split(" "));
// Endings that name a part of something, as in CottageRoof or OwlFace.
const PARTS = new Set("Body Deep Face Light Lights Spin Bands Glass Roof Frame Sails Rim Water Lid Tag Shine Veil Fire Lamp Pointer Vane Post Door Handle Base Wheel Wheels".split(" "));
// Groups with only names like these are one character or container, not a collection.
const ANATOMY = /^(left|right|upper|lower|front|back)*(body|lid|base|head|neck|torso|chest|waist|hips?|pelvis|arms?|legs?|hands?|foot|feet|door|handle|wheels?)?[lr]?$/i;
const GENERIC = /^(mesh|object|cube|cylinder|sphere|plane|node|geometry|group|polysurface|defaultmaterial|material|circle|icosphere|cone|torus|grid|curve|suzanne)[\s_.-]*\d*$/i;

const clean = (n: string) => n.replace(/\.\d{3,}$/, "");
const mostly = (list: unknown[], ok: number) => ok >= 2 && ok >= list.length * 0.6;

function collect(units: Unit[], keyOf: (u: Unit) => string, tagsOf: (u: Unit) => string[] = () => []): Piece[] {
  const out = new Map<string, Piece>();
  for (const u of units) {
    const name = keyOf(u) || u.name;
    let p = out.get(name.toLowerCase());
    if (!p) out.set(name.toLowerCase(), (p = { name, keys: [], tags: [] }));
    p.keys.push(u.key);
    for (const t of tagsOf(u)) if (!p.tags.includes(t)) p.tags.push(t);
  }
  return [...out.values()];
}
const materialTag = (word: string) => (MATERIAL_WORDS.has(word.toLowerCase()) ? [word.toLowerCase()] : []);

/** True when pieces are piled on one spot or laid out apart. Parts of one assembled thing do neither. */
function looksLikeCollection(units: Unit[], pieces: Piece[]): boolean {
  const by = new Map(units.map((u) => [u.key, u.box]));
  const boxes = pieces.slice(0, 80).map((p) => p.keys.map((k) => by.get(k)!).reduce((a, b) => a.map((v, i) => (i < 3 ? Math.min(v, b[i]) : Math.max(v, b[i])))));
  const volume = (b: number[]) => [0, 1, 2].reduce((v, i) => v * Math.max(b[i + 3] - b[i], 1e-4), 1);
  const ratios: number[] = [];
  let alone = 0;
  boxes.forEach((a, i) => {
    let touching = false;
    boxes.forEach((b, j) => {
      if (i === j) return;
      const d = [0, 1, 2].map((k) => Math.min(a[k + 3], b[k + 3]) - Math.max(a[k], b[k]));
      if (d.every((v) => v > -0.002)) touching = true;
      if (j > i) {
        const shared = d.every((v) => v > 0) ? d[0] * d[1] * d[2] : 0;
        ratios.push(shared / (volume(a) + volume(b) - shared));
      }
    });
    if (!touching) alone++;
  });
  ratios.sort((x, y) => x - y);
  return alone >= boxes.length * 0.8 || (ratios[ratios.length >> 1] ?? 0) > 0.25;
}

/** sure: the names are clear enough to split without asking. file is the file's own name, without its extension. */
export function suggest(units: Unit[], file = ""): { pieces: Piece[]; sure: boolean } {
  const whole = { pieces: [] as Piece[], sure: false };
  if (units.length < 2) return whole;

  // Birch.fbx holding Birch_bark and Birch_leafA is one tree.
  if (file && units.every((u) => u.name.toLowerCase().startsWith(file.toLowerCase() + "_"))) return whole;

  // Splits "Maple_leafA" at its last underscore. Sides and plain numbers aren't part names.
  const tail = (u: Unit) => {
    const m = /^(.+)_([^_]+)$/.exec(clean(u.name));
    return m && !/^(\d+|[fr]?[lr]|[fr]|left|right|front|back|rear)$/i.test(m[2]) && !GENERIC.test(clean(u.name)) ? { thing: m[1], part: m[2] } : null;
  };
  const siblings = new Map<string, number>(), sharedBy = new Map<string, Set<string>>();
  for (const t of units.map(tail)) if (t) {
    siblings.set(t.thing, (siblings.get(t.thing) ?? 0) + 1);
    sharedBy.set(t.part, (sharedBy.get(t.part) ?? new Set()).add(t.thing));
  }

  // Thing__Material, and Thing__Part__Material.
  if (mostly(units, units.filter((u) => u.name.includes("__")).length)) {
    const pieces = collect(units, (u) => clean(u.name).split("__")[0], (u) => materialTag(clean(u.name).split("__").pop()!));
    return pieces.length < 2 || pieces.every((p) => ANATOMY.test(p.name)) ? whole : { pieces, sure: true };
  }

  // Thing_Material, recognised because the ending is the name of the object's material.
  const ending = (u: Unit) => {
    const m = /^(.+)_([^_]+)$/.exec(clean(u.name));
    return m && u.materials.some((x) => clean(x).toLowerCase() === m[2].toLowerCase()) ? m : null;
  };
  if (mostly(units, units.filter(ending).length)) {
    const thingOf = (u: Unit) => { const t = tail(u); return ending(u)?.[1] ?? (t && siblings.get(t.thing)! > 1 ? t.thing : clean(u.name)); };
    const pieces = collect(units, thingOf, (u) => materialTag(ending(u)?.[2] ?? ""));
    return pieces.length < 2 || pieces.every((p) => ANATOMY.test(p.name)) ? whole : { pieces, sure: true };
  }

  // Thing_part, recognised because different things share the same part names, as in Maple_bark and Oak_bark.
  if (mostly(units, units.filter((u) => (sharedBy.get(tail(u)?.part ?? "")?.size ?? 0) > 1).length)) {
    const pieces = collect(units, (u) => tail(u)?.thing ?? clean(u.name), (u) => materialTag(tail(u)?.part ?? ""));
    return pieces.length < 2 || pieces.every((p) => ANATOMY.test(p.name)) ? whole : { pieces, sure: true };
  }

  // ThingPart, plus Group_Thing where the group becomes a tag.
  const names = new Set(units.map((u) => clean(u.name)));
  const camel = (n: string) => /^(.*[a-z0-9])([A-Z][a-z]+)$/.exec(n);
  const spread = new Map<string, Set<string>>();
  for (const n of names) { const c = camel(n); if (c) spread.set(c[2], (spread.get(c[2]) ?? new Set()).add(c[1])); }
  const isPart = (s: string) => PARTS.has(s);
  const strong = new Map<string, number>();
  for (const n of names) { const c = camel(n); if (c && isPart(c[2])) strong.set(c[1], (strong.get(c[1]) ?? 0) + 1); }
  const thing = (u: Unit) => {
    // Copies with made-up names, such as geometry_0.001, have nothing in common.
    if (GENERIC.test(clean(u.name))) return u.name;
    const n = clean(u.name), c = camel(n);
    const numbered = /^(.+)_\d+$/.exec(n);
    if (numbered && names.has(numbered[1])) return numbered[1];
    if (!c) return n;
    const count = strong.get(c[1]) ?? 0;
    return (isPart(c[2]) && (names.has(c[1]) || count >= 2)) || count >= 2 ? c[1] : n;
  };
  const prefixes = new Map<string, number>();
  for (const n of names) { const i = n.indexOf("_"); if (i > 0) prefixes.set(n.slice(0, i), (prefixes.get(n.slice(0, i)) ?? 0) + 1); }
  const pieces = collect(units, thing, (u) => {
    const group = u.name.split("_")[0];
    return u.name.includes("_") && (prefixes.get(group) ?? 0) >= 3 ? [group.toLowerCase()] : [];
  });
  if (pieces.length < 2) return whole;
  const patterned = [...spread].some(([s, p]) => isPart(s) && p.size >= 3);
  const generic = units.filter((u) => GENERIC.test(clean(u.name))).length > units.length / 2;
  return { pieces, sure: !generic && pieces.length <= 400 && (patterned || looksLikeCollection(units, pieces)) };
}

/** Reapplies a saved arrangement after the file changed. Objects it doesn't know are grouped by name. */
export function reapply(units: Unit[], plan: Piece[], file = ""): Piece[] {
  const known = new Set(units.map((u) => u.key)), placed = new Set(plan.flatMap((p) => p.keys));
  const kept = plan.map((p) => ({ ...p, keys: p.keys.filter((k) => known.has(k)) })).filter((p) => p.keys.length);
  const fresh = units.filter((u) => !placed.has(u.key));
  const extra = suggest(fresh, file).pieces;
  return [...kept, ...(extra.length ? extra : fresh.map((u) => ({ name: u.name, keys: [u.key], tags: [] })))];
}
