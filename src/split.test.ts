import assert from "node:assert/strict";
import test from "node:test";
import { reapply, suggest, type Unit } from "./split.ts";

const box = (x = 0, s = 1) => [x, 0, 0, x + s, s, s];
const units = (names: string, at: (i: number) => number[] = () => box(), mat = (n: string) => n): Unit[] =>
  names.split(" ").map((n, i) => ({ key: n, name: n, materials: [mat(n)], box: at(i) }));
const show = (u: Unit[]) => { const s = suggest(u); return (s.sure ? "split: " : "ask: ") + s.pieces.map((p) => p.name).join(" "); };

test("Thing__Material", () => {
  const s = suggest(units("core_crate__Accent core_crate__Glass crate__Lid crate__Steel.001 safe__Body"));
  assert.deepEqual(s.pieces, [
    { name: "core_crate", keys: ["core_crate__Accent", "core_crate__Glass"], tags: ["glass"] },
    { name: "crate", keys: ["crate__Lid", "crate__Steel.001"], tags: ["steel"] },
    { name: "safe", keys: ["safe__Body"], tags: [] },
  ]);
  assert.equal(show(units("ForemanBoss__ArmL__Body ForemanBoss__Head__Glow ReconDrone__Body__Dark")), "split: ForemanBoss ReconDrone");
});
test("Thing_Material", () => {
  assert.equal(show(units("Swing_Set_Steel Swing_Set_Wood Slide_Steel", undefined, (n) => n.split("_").pop()!)), "split: Swing_Set Slide");
});
test("Thing_part shared between things", () => {
  assert.equal(show(units("Maple_leafA Maple_bark Oak_leafA Oak_bark Hedge_leafA RockSmall_rock")), "split: Maple Oak Hedge RockSmall");
  assert.equal(show(units("H18_G8 H27_G1 H18_G1 H27_G8 H6_G1")), "split: H18 H27 H6");
  assert.equal(suggest(units("Birch_bark Birch_leafA Birch_leafB"), "Birch").pieces.length, 0);
  // Mostly material endings, with a few parts named by hand.
  const s = suggest(units("Dock_wood Dock_trunk Tent_blue Tent_red Blimp_body Blimp_fins", undefined, (n) => (n.startsWith("Blimp") ? "white" : n.split("_").pop()!)));
  assert.deepEqual(s.pieces.map((p) => p.name), ["Dock", "Tent", "Blimp"]);
  // A car's corners are not separate things.
  assert.match(show(units("Rim_FL Rim_RR Tire_FL Tire_RR Hub_FL Glass", (i) => box(i * 0.9))), /^ask: /);
});
test("made-up names are kept apart", () => {
  assert.equal(suggest(units("geometry_0 geometry_0.001 geometry_0.002")).pieces.length, 3);
});
test("one container or character stays whole", () => {
  for (const n of ["Body__Band Body__Glow Lid__Inner", "Head__Armor LeftFoot__Boot LeftLowerArm__Dark UpperTorso__Trim", "Left__Hand__Armor Right__Hand__Armor"]) assert.equal(show(units(n)), "ask: ");
});
test("Group_Thing stays separate, ThingPart is joined", () => {
  const s = suggest(units("Charm_brolly Charm_candy Charm_kite Charm_sock MiniBands MiniBody MiniCloud MiniDeep MiniFace"));
  assert.equal(s.sure, true);
  assert.deepEqual(s.pieces.map((p) => p.name), ["Charm_brolly", "Charm_candy", "Charm_kite", "Charm_sock", "Mini"]);
  assert.deepEqual(s.pieces[0].tags, ["charm"]);
  assert.equal(show(units("LanternTree LanternTreeLights LanternTreeSmall LanternTreeSmallLights Bell BellFrame CloudBank")), "split: LanternTree LanternTreeSmall Bell CloudBank");
});
test("parts of one assembled object are only offered", () => {
  assert.match(show(units("barrel slide frame screws", (i) => box(i * 0.9))), /^ask: /);
  assert.match(show(units("Mesh_0 Mesh_1 Mesh_2", (i) => box(i * 5))), /^ask: /);
});
test("Blender's default names don't split a prop by itself", () => {
  assert.match(show(units("Cone Cone.001 Torus Torus.001 Torus.002")), /^ask: /);
});
test("a saved arrangement survives a changed file", () => {
  const out = reapply(units("a__Steel b__Steel c__Steel d__Wood d__Steel"), [{ name: "both", keys: ["a__Steel", "b__Steel", "gone"], tags: [] }]);
  assert.deepEqual(out.map((p) => [p.name, p.keys.length]), [["both", 2], ["c", 1], ["d", 2]]);
});
