// Avisos de licencia de lo que va dentro de los programas: `node tools/notices.mjs <salida>`
// Solo cuenta lo que se enlaza para Windows; las herramientas de compilación quedan fuera.
// Se detiene si a algo le falta la licencia: es preferible no empaquetar a empaquetar sin su aviso.
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync, readdirSync, statSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";

const root = resolve(import.meta.dirname, "..");
const TARGET = "x86_64-pc-windows-msvc";
const cargo = (cwd, ...args) => execFileSync("cargo", args, { cwd, encoding: "utf8", maxBuffer: 1 << 28 });

/** Paquetes enlazados en un programa, sin macros ni dependencias de compilación. */
function linked(cwd, roots) {
  const all = new Map(JSON.parse(cargo(cwd, "metadata", "--format-version", "1", "--locked", "--filter-platform", TARGET)).packages.map((p) => [`${p.name} ${p.version}`, p]));
  const select = roots.flatMap((r) => ["-p", r]);
  const tree = cargo(cwd, "tree", ...select, "--locked", "--target", TARGET, "-e", "normal,no-proc-macro", "--prefix", "none", "--no-dedupe", "-f", "{p}");
  const ids = new Set(tree.split("\n").map((l) => /^(\S+) v(\S+)/.exec(l)).filter(Boolean).map((m) => `${m[1]} ${m[2]}`));
  return [...ids].map((id) => all.get(id) ?? fail(`sin datos de ${id}`)).filter((p) => p.source !== null);
}

function fail(why) {
  console.error(`notices: ${why}`);
  process.exit(1);
}

const LICENSE_FILE = /^(licen[cs]e|copying|copyright|notice|unlicense|patents)([-._].*)?$/i;

/** Textos de licencia que trae un paquete, también en una carpeta `LICENSES`. */
function texts(dir) {
  const out = [];
  for (const name of readdirSync(dir).sort()) {
    const path = join(dir, name);
    if (statSync(path).isFile() ? LICENSE_FILE.test(name) && !/\.(rs|toml|json)$/i.test(name) : /^licen[cs]es?$/i.test(name)) {
      if (statSync(path).isFile()) out.push(readFileSync(path, "utf8"));
      else for (const f of readdirSync(path).sort()) if (statSync(join(path, f)).isFile()) out.push(readFileSync(join(path, f), "utf8"));
    }
  }
  return out.map((t) => t.replace(/^\uFEFF/, "").replace(/\r\n?/g, "\n").replace(/[ \t]+$/gm, "").trim()).filter(Boolean);
}

/** Textos que faltan en el paquete publicado, copiados de su repositorio oficial. */
const MISSING = { "alloc-stdlib": "alloc-stdlib.txt", "webview2-com": "webview2-rs.txt", "webview2-com-sys": "webview2-rs.txt" };
/** Componentes que viajan dentro de otro paquete. La versión obliga a revisarlos si este cambia. */
const EMBEDDED = [
  { by: "webview2-com-sys 0.39.1", name: "Microsoft WebView2 Loader", version: "1.0.3650.58", license: "BSD-3-Clause", url: "https://www.nuget.org/packages/Microsoft.Web.WebView2/1.0.3650.58", file: "webview2-loader-1.0.3650.58.txt" },
  { name: "Rust Standard Library", version: rustc(), license: "MIT OR Apache-2.0", url: "https://github.com/rust-lang/rust", file: "rust-std.txt" },
];

function rustc() {
  return execFileSync("rustc", ["--version"], { cwd: root, encoding: "utf8" }).split(" ")[1];
}
const kept = (file) => readFileSync(join(root, "tools/licenses", file), "utf8").trim();

const found = new Map();
const add = (name, version, license, url, body) => {
  if (!license) fail(`${name} ${version} no declara licencia`);
  if (!body.length) fail(`${name} ${version} no trae el texto de su licencia; añádelo a tools/licenses`);
  found.set(`${name} ${version}`, { name, version, license, url, body });
};

for (const p of [...linked(root, ["swapskreen", "swap-hook"]), ...linked(join(root, "apps/settings/src-tauri"), ["swapskreen-settings"])]) {
  const own = texts(dirname(p.manifest_path));
  add(p.name, p.version, p.license, p.repository ?? `https://crates.io/crates/${p.name}`, own.length ? own : MISSING[p.name] ? [kept(MISSING[p.name])] : []);
}

// Paquetes npm que acaben en la página del panel. Los de desarrollo (TypeScript) no se distribuyen.
const panel = join(root, "apps/settings");
const lock = JSON.parse(readFileSync(join(panel, "package-lock.json"), "utf8"));
for (const [path, p] of Object.entries(lock.packages)) {
  if (!path || p.dev || p.devOptional) continue;
  const dir = join(panel, path);
  if (!existsSync(dir)) { if (p.optional) continue; fail(`falta ${path}; ejecuta npm ci`); }
  add(path.split("node_modules/").pop(), p.version, p.license, `https://www.npmjs.com/package/${path.split("node_modules/").pop()}`, texts(dir));
}

for (const e of EMBEDDED) {
  if (e.by && !found.has(e.by)) fail(`${e.name}: ya no se usa ${e.by}; revisa su versión y su licencia`);
  if (e.file === "rust-std.txt" && !kept(e.file).includes(`rustc ${e.version} `)) fail(`tools/licenses/rust-std.txt es de otra versión de Rust (${e.version})`);
  add(e.name, e.version, e.license, e.url, [kept(e.file)]);
}

const list = [...found.values()].sort((a, b) => a.name.toLowerCase().localeCompare(b.name.toLowerCase(), "en") || a.version.localeCompare(b.version, "en"));
const same = new Map();
for (const p of list) for (const t of p.body) same.set(t, [...(same.get(t) ?? []), `${p.name} ${p.version}`]);
const line = "=".repeat(80);
const out = [
  "SwapSkreen: avisos de terceros / third-party notices", "",
  "Los programas de SwapSkreen incluyen el software siguiente. Cada componente conserva",
  "sus autores y su licencia; la de SwapSkreen (MIT) está en LICENSE.", "",
  "La interfaz de JavaScript de Tauri (@tauri-apps/api) va dentro del componente «tauri».",
  "De los componentes con licencia MPL-2.0 se usa el código sin modificar; su fuente está en la",
  "dirección indicada y en https://crates.io.", "",
  line, `COMPONENTES (${list.length})`, line, "",
  ...list.map((p) => `${p.name} ${p.version}\n    ${p.license}\n    ${p.url}`), "",
  line, "TEXTOS", line,
];
for (const [text, users] of same) out.push("", "-".repeat(80), `Se aplica a: ${[...new Set(users)].join(", ")}`, "-".repeat(80), "", text);
if (!process.argv[2]) fail("falta la ruta de salida");
writeFileSync(resolve(process.argv[2]), out.join("\n").replace(/\n/g, "\r\n") + "\r\n");
console.log(`${list.length} componentes, ${same.size} textos distintos`);
