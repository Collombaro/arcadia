// Baixa Legendary, gogdl e Nile para src-tauri/binaries, com versão e SHA-256
// fixados. O Tauri exige o target do Rust no fim do nome de cada arquivo.
//
// Para atualizar uma CLI: troque a tag, rode o script, confira o arquivo novo e
// copie o hash que aparece no erro.
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { chmod, mkdir, readFile, rename, writeFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import path from "node:path";

const TOOLS = {
  legendary: {
    repo: "legendary-gl/legendary",
    tag: "0.21.1",
    windows: ["legendary_windows_x64.exe", "6be77857dc0a6dd33ea7442ce8b5291944ec6da53757f81ca95b57ce794baf5b"],
    linux: ["legendary_linux_x64", "dbed33bbe96031e65858233e4badf0a1d401bb6cb0cc995d1237cf3a0c826a45"],
  },
  gogdl: {
    repo: "Heroic-Games-Launcher/heroic-gogdl",
    tag: "v1.4.1",
    windows: ["gogdl_windows_x86_64.exe", "ae91ff7fd5dab8d1231b374cfe6f4c8802cee26a20016f2f34b527df033f1861"],
    linux: ["gogdl_linux_x86_64", "685d550ee0ccc509e368da375822a44226206ffe39c5ed1bb8967014aab3dd2c"],
  },
  nile: {
    repo: "imLinguin/nile",
    tag: "v1.2.0",
    windows: ["nile_windows_x86_64.exe", "6531790c59f78cea4a8743bf0582d5afda7fb887f5c143391d7339ad0f42ab88"],
    linux: ["nile_linux_x86_64", "d73519514df9d52c50c6feec629373cc3a0d9504e087b6c7372a8ca8a95e7bfe"],
  },
};

const outDir = path.join(path.dirname(fileURLToPath(import.meta.url)), "..", "src-tauri", "binaries");

function target() {
  if (process.env.TAURI_ENV_TARGET_TRIPLE) return process.env.TAURI_ENV_TARGET_TRIPLE;
  const info = execFileSync("rustc", ["-vV"], { encoding: "utf8" });
  return info.match(/^host: (\S+)/m)[1];
}

const sha256 = (data) => createHash("sha256").update(data).digest("hex");

async function fetchTool(name, triple) {
  const os = triple.includes("windows") ? "windows" : "linux";
  const { repo, tag, [os]: [asset, expected] } = TOOLS[name];
  const file = path.join(outDir, `${name}-${triple}${os === "windows" ? ".exe" : ""}`);

  const current = await readFile(file).catch(() => null);
  if (current && sha256(current) === expected) return `${name} ${tag}: ok`;

  const url = `https://github.com/${repo}/releases/download/${tag}/${asset}`;
  const response = await fetch(url);
  if (!response.ok) throw new Error(`${url}: HTTP ${response.status}`);
  const data = Buffer.from(await response.arrayBuffer());
  const actual = sha256(data);
  if (actual !== expected) throw new Error(`${name} ${tag}: SHA-256 ${actual}, esperado ${expected}`);

  // Grava ao lado e renomeia, para nunca deixar um .exe pela metade.
  await writeFile(`${file}.tmp`, data);
  await chmod(`${file}.tmp`, 0o755);
  await rename(`${file}.tmp`, file);
  return `${name} ${tag}: baixado`;
}

const triple = target();
if (!triple.startsWith("x86_64-") || !/windows|linux/.test(triple)) {
  throw new Error(`Sem CLIs para ${triple}. A Arcádia suporta Windows x64 (e Linux x64 para desenvolvimento).`);
}
await mkdir(outDir, { recursive: true });
for (const line of await Promise.all(Object.keys(TOOLS).map((name) => fetchTool(name, triple)))) {
  console.log(line);
}
