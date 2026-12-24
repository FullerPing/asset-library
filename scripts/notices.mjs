// Writes public/THIRD-PARTY-NOTICES.txt, which ships inside the app. Run after changing dependencies: npm run notices
import { execFileSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";

const read = (f) => readFileSync(f, "utf8").replace(/\r/g, "").trim();
const licenses = (dir) => readdirSync(dir).filter((f) => /^(licen[cs]e|copying|notice)/i.test(f) && !f.endsWith(".rs")).sort()
  .flatMap((f) => { try { return [read(join(dir, f))]; } catch { return []; } });

const packages = [];
const seen = new Set();
const npm = (name, from) => {
  let base = from;
  while (!existsSync(join(base, "node_modules", name))) {
    if (dirname(base) === base) return;
    base = dirname(base);
  }
  const dir = join(base, "node_modules", name);
  if (seen.has(dir)) return;
  seen.add(dir);
  const p = JSON.parse(read(join(dir, "package.json")));
  packages.push({ id: p.name + " " + p.version, license: p.license, source: "https://www.npmjs.com/package/" + p.name, texts: licenses(dir) });
  for (const d of Object.keys(p.dependencies ?? {})) npm(d, dir);
};
for (const d of Object.keys(JSON.parse(read("package.json")).dependencies)) npm(d, process.cwd());

const meta = JSON.parse(execFileSync("cargo", ["metadata", "--format-version", "1", "--filter-platform", "x86_64-pc-windows-msvc", "--manifest-path", "src-tauri/Cargo.toml"], { encoding: "utf8", maxBuffer: 1 << 28 }));
const nodes = new Map(meta.resolve.nodes.map((n) => [n.id, n]));
const used = new Set();
const queue = [meta.resolve.root];
while (queue.length) {
  const id = queue.pop();
  if (used.has(id)) continue;
  used.add(id);
  for (const d of nodes.get(id).deps) if (d.dep_kinds.some((k) => k.kind === null)) queue.push(d.pkg);
}
for (const p of meta.packages) {
  if (!used.has(p.id) || p.id === meta.resolve.root) continue;
  packages.push({ id: p.name + " " + p.version, license: p.license, source: p.repository ?? "https://crates.io/crates/" + p.name, texts: licenses(dirname(p.manifest_path)) });
}
packages.push({ id: "Draco decoder", license: "Apache-2.0", source: "https://github.com/google/draco", texts: [read("node_modules/typescript/LICENSE.txt").split("END OF TERMS AND CONDITIONS")[0] + "END OF TERMS AND CONDITIONS"] });
packages.sort((a, b) => a.id.localeCompare(b.id));

// Many packages share a licence word for word, so each text is printed once.
const texts = new Map();
for (const p of packages) for (const t of p.texts) texts.set(t, [...(texts.get(t) ?? []), p.id]);
const rule = "\n\n" + "-".repeat(78) + "\n";
writeFileSync("public/THIRD-PARTY-NOTICES.txt",
  "Asset Library includes the following third-party software. The source of each is at the address given.\n\n"
  + packages.map((p) => p.id + " (" + p.license + ") " + p.source).join("\n")
  + [...texts].map(([t, ids]) => rule + "Applies to: " + ids.join(", ") + "\n\n" + t).join("") + "\n");
console.log(packages.length + " packages, " + texts.size + " licence texts");
