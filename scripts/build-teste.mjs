// Compila a Arcádia Teste para mandar ao PC onde ela já está instalada. Troca a
// otimização final do Rust (LTO) por compilação incremental e deixa Legendary,
// gogdl e Nile fora do instalador, que instalando por cima mantém os que já
// estão lá. Para a primeira instalação, ou quando a versão de uma delas mudar:
// npm run build:teste -- --completo
// Outros argumentos vão para o `tauri build`, por exemplo --target.
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

const args = process.argv.slice(2);
const full = args.includes("--completo");
const config = full ? [] : ["--config", JSON.stringify({ bundle: { externalBin: [] } })];
const tauri = fileURLToPath(new URL("../node_modules/@tauri-apps/cli/tauri.js", import.meta.url));

const { status } = spawnSync(
  process.execPath,
  [
    tauri,
    "build",
    "--features",
    "clean",
    "--config",
    "src-tauri/tauri.clean-build.conf.json",
    ...config,
    ...args.filter((arg) => arg !== "--completo"),
  ],
  {
    cwd: fileURLToPath(new URL("..", import.meta.url)),
    stdio: "inherit",
    env: {
      ...process.env,
      CARGO_PROFILE_RELEASE_LTO: "false",
      CARGO_PROFILE_RELEASE_CODEGEN_UNITS: "16",
      CARGO_PROFILE_RELEASE_INCREMENTAL: "true",
    },
  },
);
process.exit(status ?? 1);
