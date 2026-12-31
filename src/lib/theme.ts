import type { Theme } from "./api";
import { keep, load } from "./saved";

type Look = Pick<Theme, "base" | "scene" | "vars">;

/** O último tema aplicado, para o app abrir já com ele. */
const STORED = "tema";

/** Sem nada guardado, não há variáveis: valem as do `:root`. */
export const storedTheme = () => load<Look>(STORED, { base: "dark", scene: null, vars: {} });

export function applyTheme({ base, scene, vars }: Look) {
  const root = document.documentElement;
  // Nada do tema anterior fica.
  root.removeAttribute("style");
  for (const [name, value] of Object.entries(vars ?? {})) root.style.setProperty(name, value);
  root.style.colorScheme = base;
  keep(STORED, { base, scene, vars });
}
