// Monta o `latest.json` que a Arcádia instalada lê para saber se há versão nova.
// Uso: node scripts/latest-json.mjs <pasta com Arcadia-setup.exe.sig>
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const out = process.argv[2];
const { version } = JSON.parse(readFileSync(new URL("../package.json", import.meta.url), "utf8"));
const signature = readFileSync(join(out, "Arcadia-setup.exe.sig"), "utf8").trim();
const url = `https://github.com/Collombaro/arcadia/releases/download/v${version}/Arcadia-setup.exe`;
const latest = {
  version,
  pub_date: new Date().toISOString(),
  platforms: { "windows-x86_64": { signature, url } },
};
writeFileSync(join(out, "latest.json"), JSON.stringify(latest, null, 2) + "\n");
