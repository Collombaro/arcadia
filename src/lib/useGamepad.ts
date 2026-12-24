import { useEffect, useRef } from "react";
import { t } from "./i18n";

type Direction = "left" | "right" | "up" | "down" | "lt" | "rt";
export type Press = Direction | "a" | "b" | "x" | "y" | "lb" | "rb" | "start";

/** Segurar estes repete. */
const DIRECTIONS = new Set<Press>(["left", "right", "up", "down", "lt", "rt"]);

/** Botões do mapeamento padrão do navegador (controle de Xbox). */
const BUTTONS: [number, Press][] = [
  [0, "a"],
  [1, "b"],
  [2, "x"],
  [3, "y"],
  [4, "lb"],
  [5, "rb"],
  [6, "lt"],
  [7, "rt"],
  [9, "start"],
  [12, "up"],
  [13, "down"],
  [14, "left"],
  [15, "right"],
];
const KEYS: Record<string, Press> = {
  ArrowLeft: "left",
  ArrowRight: "right",
  ArrowUp: "up",
  ArrowDown: "down",
  " ": "x",
  F2: "y",
  F11: "start",
  Home: "lt",
  End: "rt",
  Enter: "a",
  Escape: "b",
  PageUp: "lb",
  PageDown: "rb",
};
const POLL = 60;
/** Segurando a direção: a primeira repetição demora, as outras não. */
const REPEAT = [400, 140];

/** De onde veio o último comando: as dicas na tela mostram os botões dele. */
export type Device = "xbox" | "playstation" | "keyboard";

/** O controle ligado. O da Sony se apresenta pelo nome ou pelo código do fabricante. */
export function padDevice(): Exclude<Device, "keyboard"> | undefined {
  const pad = navigator.getGamepads().find((pad) => pad?.connected);
  return pad ? kind(pad) : undefined;
}

const kind = (pad: Gamepad) => (/054c|dualshock|dualsense|playstation/i.test(pad.id) ? "playstation" : "xbox");

/** O que as dicas da tela explicam. */
export type Action = "a" | "b" | "x" | "y" | "down" | "jump" | "store" | "start" | "sides";

/** O nome do botão em cada aparelho, para quem usa leitor de tela. */
export const BUTTON_NAMES: Record<Device, Record<Action, string>> = {
  xbox: { a: "A", b: "B", x: "X", y: "Y", down: t("Baixo"), jump: "LT RT", store: "LB RB", start: "Menu", sides: t("Lados") },
  playstation: {
    a: t("Xis"),
    b: t("Círculo"),
    x: t("Quadrado"),
    y: t("Triângulo"),
    down: t("Baixo"),
    jump: "L2 R2",
    store: "L1 R1",
    start: "Options",
    sides: t("Lados"),
  },
  keyboard: {
    a: "Enter",
    b: "Esc",
    x: t("Espaço"),
    y: "F2",
    down: t("Seta para baixo"),
    jump: "Home End",
    store: "PgUp PgDn",
    start: "F11",
    sides: t("Setas"),
  },
};

/**
 * Controle e teclado. Só vale com a janela em foco: durante o jogo, os mesmos
 * botões não podem mexer na Arcádia.
 */
export function useGamepad(onPress: (press: Press, device: Device) => void) {
  const handler = useRef(onPress);
  handler.current = onPress;

  useEffect(() => {
    const held = new Map<Press, number>();
    // O que já está apertado ao abrir não conta como um novo aperto.
    let first = true;
    const timer = setInterval(() => {
      const down = new Set<Press>();
      let from: Device = "xbox";
      for (const pad of navigator.getGamepads()) {
        if (!pad) continue;
        const before = down.size;
        for (const [index, press] of BUTTONS) if (pad.buttons[index]?.pressed) down.add(press);
        if (pad.axes[0] < -0.6) down.add("left");
        if (pad.axes[0] > 0.6) down.add("right");
        if (pad.axes[1] < -0.6) down.add("up");
        if (pad.axes[1] > 0.6) down.add("down");
        if (down.size > before) from = kind(pad);
      }
      const now = performance.now();
      const focused = document.hasFocus();
      for (const press of held.keys()) if (!down.has(press)) held.delete(press);
      for (const press of down) {
        const next = held.get(press);
        if (next === undefined) {
          held.set(press, now + REPEAT[0]);
          if (focused && !first) handler.current(press, from);
        } else if (DIRECTIONS.has(press) && focused && now >= next) {
          held.set(press, now + REPEAT[1]);
          handler.current(press, from);
        }
      }
      first = false;
    }, POLL);

    function key(event: KeyboardEvent) {
      const press = KEYS[event.key];
      // Enter e Espaço num botão já acionam o botão.
      if (!press || ((press === "a" || press === "x") && event.target instanceof HTMLButtonElement)) return;
      event.preventDefault();
      handler.current(press, "keyboard");
    }
    window.addEventListener("keydown", key);
    return () => {
      clearInterval(timer);
      window.removeEventListener("keydown", key);
    };
  }, []);
}
