// Junta as licenças do que vai dentro do instalador (Legendary, gogdl, Nile, a fonte
// Archivo e as dependências do app) em src-tauri/notices/THIRD-PARTY-NOTICES.txt.
// Gerado a cada build a partir dos lockfiles, para não ficar desatualizado.
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("..", import.meta.url));
const json = (file) => JSON.parse(readFileSync(file, "utf8"));
const app = json(join(root, "package.json"));

/** Os textos de licença que um pacote traz, sem repetir o mesmo arquivo. */
function licenseTexts(dir) {
  return readdirSync(dir, { withFileTypes: true })
    .filter((entry) => entry.isFile() && /^(licen[cs]e|copying|notice|unlicense|copyright)/i.test(entry.name))
    .map((entry) => entry.name)
    .sort()
    .map((name) => readFileSync(join(dir, name), "utf8").replaceAll("\r\n", "\n").trim());
}

/** As ferramentas das lojas, com a versão fixada em fetch-sidecars.mjs. */
function tools() {
  const source = readFileSync(join(root, "scripts/fetch-sidecars.mjs"), "utf8");
  const found = [...source.matchAll(/(\w+): \{\s*repo: "([^"]+)",\s*tag: "([^"]+)"/g)];
  if (found.length === 0) throw new Error("Nenhuma ferramenta encontrada em fetch-sidecars.mjs.");
  return found.map(([, name, repo, tag]) => `${name} ${tag} (GPL-3.0)\nCódigo-fonte: https://github.com/${repo}/tree/${tag}`);
}

/** Dependências da interface que entram no app, com as que elas puxam. */
function npmPackages() {
  const found = new Map();
  const queue = Object.keys(app.dependencies);
  while (queue.length) {
    const name = queue.pop();
    if (found.has(name)) continue;
    const dir = join(root, "node_modules", name);
    if (!existsSync(dir)) throw new Error(`Falta ${name} em node_modules. Rode npm ci.`);
    const pkg = json(join(dir, "package.json"));
    found.set(name, { name, version: pkg.version, license: pkg.license, url: `https://www.npmjs.com/package/${name}`, dir });
    queue.push(...Object.keys(pkg.dependencies ?? {}));
  }
  return [...found.values()];
}

/** Bibliotecas Rust compiladas no app para Windows. Ferramentas de build ficam de fora. */
function crates() {
  const metadata = JSON.parse(
    execFileSync(
      "cargo",
      ["metadata", "--format-version", "1", "--locked", "--manifest-path", join(root, "src-tauri/Cargo.toml"), "--filter-platform", "x86_64-pc-windows-msvc"],
      { encoding: "utf8", maxBuffer: 64 * 1024 * 1024 },
    ),
  );
  const nodes = new Map(metadata.resolve.nodes.map((node) => [node.id, node]));
  const seen = new Set();
  const queue = [metadata.resolve.root];
  while (queue.length) {
    const id = queue.pop();
    if (seen.has(id)) continue;
    seen.add(id);
    queue.push(...nodes.get(id).deps.filter((dep) => dep.dep_kinds.some((k) => k.kind === null)).map((dep) => dep.pkg));
  }
  seen.delete(metadata.resolve.root);
  return metadata.packages
    .filter((pkg) => seen.has(pkg.id))
    .map((pkg) => ({
      name: pkg.name,
      version: pkg.version,
      license: pkg.license,
      url: `https://crates.io/crates/${pkg.name}/${pkg.version}`,
      dir: dirname(pkg.manifest_path),
    }));
}

const packages = [...npmPackages(), ...crates()].sort((a, b) => a.name.localeCompare(b.name, "en") || a.version.localeCompare(b.version, "en"));
/** Texto da licença -> pacotes que o usam. */
const texts = new Map();
for (const pkg of packages) {
  for (const text of licenseTexts(pkg.dir)) {
    if (!texts.has(text)) texts.set(text, []);
    texts.get(text).push(`${pkg.name} ${pkg.version}`);
  }
}

const rule = `\n\n${"=".repeat(72)}\n\n`;
const output = [
  `Arcádia ${app.version}: licenças e avisos de terceiros\n\nA Arcádia é software livre sob a GPL-3.0-or-later (texto em LICENSE.txt).\nCódigo-fonte: https://github.com/Collombaro/arcadia/tree/v${app.version}`,
  `FERRAMENTAS DAS LOJAS\n\nProgramas separados que vão no instalador, sem alterações. O texto da GPL-3.0 está\nem LICENSE.txt. Cada uma traz por dentro o Python e bibliotecas próprias, listadas no\nrepositório dela.\n\n${tools().join("\n\n")}`,
  `BIBLIOTECAS E FONTE DO APP\n\n${packages.map((p) => `${p.name} ${p.version} (${p.license}) ${p.url}`).join("\n")}`,
  ...[...texts].map(([text, users]) => `Usado por: ${users.join(", ")}\n\n${text}`),
].join(rule);

const out = join(root, "src-tauri/notices");
mkdirSync(out, { recursive: true });
writeFileSync(join(out, "THIRD-PARTY-NOTICES.txt"), `${output}\n`);
console.log(`avisos de terceiros: ${packages.length} pacotes`);
