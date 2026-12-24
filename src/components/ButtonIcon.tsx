import type { ReactNode } from "react";
import { t } from "../lib/i18n";
import { BUTTON_NAMES, type Action, type Device } from "../lib/useGamepad";

type Pad = Exclude<Device, "keyboard">;

/** As cores do controle de verdade: é por elas que se acha o botão sem ler. */
const FACES: Record<Pad, Record<"a" | "b" | "x" | "y", ReactNode>> = {
  xbox: {
    a: <Letter color="#6fc04b">A</Letter>,
    b: <Letter color="#f2605b">B</Letter>,
    x: <Letter color="#4ea3f5">X</Letter>,
    y: <Letter color="#f8c53a">Y</Letter>,
  },
  playstation: {
    a: <Shape color="#9dbcff" d="M8 8l8 8M16 8l-8 8" />,
    b: <Shape color="#ff9191" d="M12 7a5 5 0 1 0 0 10a5 5 0 1 0 0-10z" />,
    x: <Shape color="#f5a8da" d="M8 8h8v8H8z" />,
    y: <Shape color="#74dfbd" d="M12 6.5l5.2 9H6.8z" />,
  },
};

const SHOULDERS: Record<Pad, Record<"store" | "jump", [string, string]>> = {
  xbox: { store: ["LB", "RB"], jump: ["LT", "RT"] },
  playstation: { store: ["L1", "R1"], jump: ["L2", "R2"] },
};

/** As teclas, na ordem em que aparecem no teclado. */
const KEYS: Record<Action, ReactNode[]> = {
  a: ["Enter"],
  b: ["Esc"],
  x: [t("Espaço")],
  y: ["F2"],
  down: [<Arrow key="down" turn={90} />],
  sides: [<Arrow key="left" turn={180} />, <Arrow key="right" turn={0} />],
  jump: ["Home", "End"],
  store: ["PgUp", "PgDn"],
  start: ["F11"],
};

/** O desenho do botão que faz `action` no aparelho em uso. */
export function ButtonIcon({ action, device }: { action: Action; device: Device }) {
  return (
    <span role="img" aria-label={BUTTON_NAMES[device][action]} className="inline-flex items-center gap-[0.2em] align-middle">
      {device === "keyboard" ? KEYS[action].map((key, i) => <Key key={i}>{key}</Key>) : <PadButton action={action} pad={device} />}
    </span>
  );
}

export function Key({ children }: { children: ReactNode }) {
  return (
    <kbd className="inline-flex h-[1.5em] min-w-[1.5em] items-center justify-center rounded-[0.15em] border border-b-[3px] border-edge bg-raised px-[0.35em] font-sans text-[0.9em] leading-none font-semibold text-ink">
      {children}
    </kbd>
  );
}

function PadButton({ action, pad }: { action: Action; pad: Pad }) {
  switch (action) {
    case "a":
    case "b":
    case "x":
    case "y":
      return FACES[pad][action];
    case "down":
      return <Cross arms={["down"]} />;
    case "sides":
      return <Cross arms={["left", "right"]} />;
    case "start":
      return (
        <Drawing>
          <circle cx="12" cy="12" r="10.5" className="fill-raised stroke-edge" />
          <path d="M7.5 8.5h9M7.5 12h9M7.5 15.5h9" className="stroke-ink" strokeWidth="1.8" />
        </Drawing>
      );
    case "store":
    case "jump": {
      const [left, right] = SHOULDERS[pad][action];
      const body = action === "store" ? BUMPER : TRIGGER;
      return (
        <>
          <Shoulder body={body}>{left}</Shoulder>
          <Shoulder body={body} mirrored>
            {right}
          </Shoulder>
        </>
      );
    }
  }
}

function Drawing({ width = 24, children }: { width?: number; children: ReactNode }) {
  return (
    <svg viewBox={`0 0 ${width} 24`} fill="none" aria-hidden="true" className="h-[1.5em] w-auto shrink-0">
      {children}
    </svg>
  );
}

function Letter({ color, children }: { color: string; children: string }) {
  return (
    <Drawing>
      <circle cx="12" cy="12" r="11" fill={color} />
      <Label x={12}>{children}</Label>
    </Drawing>
  );
}

function Shape({ color, d }: { color: string; d: string }) {
  return (
    <Drawing>
      <circle cx="12" cy="12" r="10.5" fill="#1b1d21" className="stroke-edge" />
      <path d={d} stroke={color} strokeWidth="2.2" strokeLinejoin="round" />
    </Drawing>
  );
}

/** O botão de cima, baixo e largo. */
const BUMPER = "M1.5 19V12A7 7 0 0 1 8.5 5H30.5A2 2 0 0 1 32.5 7V19Z";
/** O gatilho, atrás dele, alto e curvo. */
const TRIGGER = "M1.5 22.5V14C1.5 6.5 6 1.5 14 1.5H29.5A3 3 0 0 1 32.5 4.5V22.5Z";

function Shoulder({ body, mirrored, children }: { body: string; mirrored?: boolean; children: string }) {
  return (
    <Drawing width={34}>
      <path d={body} className="fill-raised stroke-edge" transform={mirrored ? "matrix(-1 0 0 1 34 0)" : undefined} />
      <Label x={17} y={body === TRIGGER ? 18 : 17} light>
        {children}
      </Label>
    </Drawing>
  );
}

function Label({ x, y = 17, light, children }: { x: number; y?: number; light?: boolean; children: string }) {
  return (
    <text x={x} y={y} textAnchor="middle" fontSize="14" fontWeight="700" fill={light ? "var(--ink)" : "#111214"}>
      {children}
    </text>
  );
}

const ARMS = { left: 90, down: 0, right: -90 };

/** O direcional, com o lado certo aceso. */
function Cross({ arms }: { arms: (keyof typeof ARMS)[] }) {
  return (
    <Drawing>
      <path d="M8.5 1.5h7v7h7v7h-7v7h-7v-7h-7v-7h7z" className="fill-raised stroke-edge" strokeLinejoin="round" />
      {arms.map((arm) => (
        <path key={arm} d="M8.5 16h7v6.5h-7z" className="fill-ink" transform={`rotate(${ARMS[arm]} 12 12)`} />
      ))}
    </Drawing>
  );
}

function Arrow({ turn }: { turn: number }) {
  return (
    <svg viewBox="0 0 16 16" fill="none" aria-hidden="true" className="size-[1em]">
      <path d="M2 8h11M8.5 3.5L13 8l-4.5 4.5" stroke="currentColor" strokeWidth="2" transform={`rotate(${turn} 8 8)`} />
    </svg>
  );
}
