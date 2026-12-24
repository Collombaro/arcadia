// Verificação única antes de dizer que algo está pronto: `npm run verificar`.
// `--rapido` faz só as regras do projeto, sem compilar.
//
// A comparação de migrações usa `origin/main`, `main` ou o ref em ARCADIA_BASE.
import { execFileSync, spawnSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

process.chdir(fileURLToPath(new URL("..", import.meta.url)));
const rapido = process.argv.includes("--rapido");
const read = (file) => readFileSync(file, "utf8");
const git = (...args) => execFileSync("git", args, { encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] });
const failures = [];

function rule(name, problems) {
  console.log(`${problems.length ? "FALHOU" : "ok    "}  ${name}`);
  for (const problem of problems) console.log(`        ${problem}`);
  if (problems.length) failures.push(name);
}

function versions() {
  const found = {
    "package.json": JSON.parse(read("package.json")).version,
    "tauri.conf.json": JSON.parse(read("src-tauri/tauri.conf.json")).version,
    "Cargo.toml": read("src-tauri/Cargo.toml").match(/^version\s*=\s*"([^"]+)"/m)?.[1],
  };
  return new Set(Object.values(found)).size === 1 ? [] : [JSON.stringify(found)];
}

function migrations() {
  const problems = [];
  const dir = "src-tauri/migrations";
  const files = readdirSync(dir).filter((f) => f.endsWith(".sql")).sort();
  const listed = [...read("src-tauri/src/db.rs").matchAll(/include_str!\("\.\.\/migrations\/([^"]+)"\)/g)].map((m) => m[1]);
  files.forEach((file, i) => {
    if (Number(file.slice(0, 4)) !== i + 1) problems.push(`${file}: esperado o número ${i + 1}`);
  });
  if (files.join() !== listed.join()) problems.push("a lista em db.rs não bate com a pasta migrations/");

  // O repositório do PC não tem remoto: lá a referência é a main local.
  const exists = (ref) => spawnSync("git", ["rev-parse", "--verify", "--quiet", `${ref}^{commit}`]).status === 0;
  const base = process.env.ARCADIA_BASE ?? (exists("origin/main") ? "origin/main" : "main");
  try {
    git("rev-parse", "--verify", "--quiet", `${base}^{commit}`);
  } catch {
    problems.push(`sem o ref ${base} para comparar (defina ARCADIA_BASE)`);
    return problems;
  }
  // O Git no Windows pode trocar o fim de linha na cópia de trabalho.
  const lines = (text) => text.replaceAll("\r\n", "\n");
  const published = git("ls-tree", "--name-only", base, `${dir}/`).split("\n").filter(Boolean);
  for (const path of published) {
    if (!existsSync(path)) problems.push(`${path}: migração publicada foi removida ou renomeada`);
    else if (lines(git("show", `${base}:${path}`)) !== lines(read(path))) problems.push(`${path}: migração publicada foi editada`);
  }
  return problems;
}

const tracked = () => git("ls-files", "-z", "--cached", "--others", "--exclude-standard").split("\0").filter(Boolean);
const textFiles = () => tracked().filter((f) => /\.(rs|tsx?|mjs|js|json|toml|sql|css|html|md|ya?ml|sh|ps1|env)$/.test(f) && !/lock/i.test(f) && existsSync(f));

function secrets() {
  const patterns = [
    ["chave ou segredo escrito no código", /(client_?secret|api_?key|refresh_?token|access_?token|password)["']?(\s*:\s*&(?:'static\s+)?str)?\s*[:=]\s*["'][A-Za-z0-9_\-]{24,}["']/i],
    ["token JWT", /eyJ[A-Za-z0-9_-]{15,}\.[A-Za-z0-9_-]{15,}\.[A-Za-z0-9_-]{10,}/],
    ["token do GitHub", /gh[pousr]_[A-Za-z0-9]{30,}/],
  ];
  const problems = [];
  for (const file of textFiles()) {
    read(file).split("\n").forEach((line, i) => {
      // Só o local é impresso, para o segredo não parar no log.
      for (const [label, re] of patterns) if (re.test(line)) problems.push(`${file}:${i + 1}: ${label}`);
    });
  }
  return problems;
}

rule("versão igual nos três arquivos", versions());
rule("migrações só acrescentadas", migrations());
rule("sem segredos no código", secrets());

function step(name, command, env = {}) {
  console.log(`\n== ${name}`);
  const result = spawnSync(command, { shell: true, stdio: "inherit", env: { ...process.env, ...env } });
  rule(name, result.status === 0 ? [] : [`comando: ${command}`]);
  return result.status === 0;
}

if (!rapido) {
  const cargo = "--locked --manifest-path src-tauri/Cargo.toml";
  const front = (existsSync("node_modules") || step("dependências", "npm ci")) && step("interface (tsc e vite)", "npm run build");
  if (front && step("ferramentas das lojas", "npm run sidecars")) {
    step("formatação", "cargo fmt --manifest-path src-tauri/Cargo.toml --check");
    step("clippy", `cargo clippy ${cargo} --all-targets -- -D warnings`);
    step("testes", `cargo test ${cargo}`);
    if (process.platform === "linux") {
      const windows = "x86_64-pc-windows-gnu";
      if (step("ferramentas das lojas (Windows)", "npm run sidecars", { TAURI_ENV_TARGET_TRIPLE: windows }))
        step("checagem para Windows", `cargo clippy ${cargo} --all-targets --target ${windows} -- -D warnings`);
    }
  }
}

console.log(failures.length ? `\nReprovado: ${failures.join(", ")}` : rapido ? "\nRegras ok (nada foi compilado)." : "\nTudo passou. Isso não substitui o teste no PC.");
process.exit(failures.length ? 1 : 0);
