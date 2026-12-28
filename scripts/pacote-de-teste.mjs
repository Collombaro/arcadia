// Parte o instalador da Arcádia Teste para a pasta que ela vigia no PC
// (`Arcadia-Teste-builds`, na Área de Trabalho). Rode depois de compilar o commit
// atual: node scripts/pacote-de-teste.mjs <instalador> <pasta de saída>
// Copie as partes primeiro e o build.json por último.
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";

const [installer, out] = process.argv.slice(2);
if (!installer || !out) throw new Error("uso: pacote-de-teste.mjs <instalador> <pasta de saída>");

const SIZE = 20 * 1024 * 1024;
const data = readFileSync(installer);
const build = execFileSync("git", ["rev-parse", "--short", "HEAD"], { encoding: "utf8" }).trim();
const parts = [];
mkdirSync(out, { recursive: true });
for (let start = 0; start < data.length; start += SIZE) {
  const name = `${build}-${parts.length + 1}.bin`;
  writeFileSync(path.join(out, name), data.subarray(start, start + SIZE));
  parts.push(name);
}
const sha256 = createHash("sha256").update(data).digest("hex");
writeFileSync(path.join(out, "build.json"), JSON.stringify({ build, sha256, parts }));
console.log(`${build}: ${parts.length} partes`);
