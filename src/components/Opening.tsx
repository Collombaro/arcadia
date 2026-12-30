import { useEffect, useRef, useState } from "react";
import { api } from "../lib/api";
import { t } from "../lib/i18n";
import { openingState, position, type OpeningState } from "../lib/syncRound";
import { STORE_NAME } from "../lib/stores";
import { Logo } from "./Logo";
import { failureText, ProgressLine } from "./SyncIndicator";

/** Guardado só enquanto a janela vive: recarregar a tela não abre de novo. */
const SEEN = "abertura";
/** Lido de tempos em tempos: um aviso de mudança pode sair antes de haver quem ouça. */
const LOOK_AGAIN = 400;
/** Quanto fica o resultado: nada a esperar, tudo certo e loja com erro. */
const NOTHING = 1000;
const ALL_GOOD = 700;
const FAILED = 1500;
/** A duração da saída, a mesma do CSS. */
const LEAVE = 300;

export const openingPending = () => window.sessionStorage.getItem(SEEN) === null;

interface Props {
  updated?: string;
  /** Terminou: hora de recarregar o que está atrás. */
  onFinished: () => void;
  onLeaving: () => void;
  onDone: () => void;
}

/**
 * A tela de abertura. Cobre tudo até as lojas terminarem de sincronizar, com ou sem
 * erro. Não dá para pular.
 */
export function Opening({ updated, onFinished, onLeaving, onDone }: Props) {
  const [state, setState] = useState<OpeningState>();
  /** `undefined` enquanto espera. */
  const [result, setResult] = useState<"nothing" | "good" | "failed">();
  const [leaving, setLeaving] = useState(false);
  const calls = useRef({ onFinished, onLeaving, onDone });
  calls.current = { onFinished, onLeaving, onDone };

  useEffect(() => {
    let stopped = false;
    let timer: number;
    let synced = false;
    const look = () =>
      void api.librarySummary().then(
        (summary) => {
          if (stopped) return;
          const next = openingState(summary.syncStarted, summary.stores);
          setState(next);
          if (next.waiting) {
            synced ||= next.done < next.total;
            timer = window.setTimeout(look, LOOK_AGAIN);
            return;
          }
          setResult(next.failed.length > 0 ? "failed" : synced ? "good" : "nothing");
        },
        // Sem o resumo não há o que esperar: nunca prende.
        () => stopped || setResult("nothing"),
      );
    look();
    return () => {
      stopped = true;
      window.clearTimeout(timer);
    };
  }, []);

  useEffect(() => {
    if (!result) return;
    calls.current.onFinished();
    const stays = result === "failed" ? FAILED : result === "good" ? ALL_GOOD : NOTHING;
    let done: number;
    const leave = window.setTimeout(() => {
      setLeaving(true);
      calls.current.onLeaving();
      done = window.setTimeout(() => {
        window.sessionStorage.setItem(SEEN, "1");
        calls.current.onDone();
      }, LEAVE);
    }, stays);
    return () => {
      window.clearTimeout(leave);
      window.clearTimeout(done);
    };
  }, [result]);

  // Nenhuma tecla chega ao app atrás. O Alt fica, para o Alt+F4.
  useEffect(() => {
    const swallow = (e: KeyboardEvent) => {
      if (e.altKey) return;
      e.preventDefault();
      e.stopImmediatePropagation();
    };
    window.addEventListener("keydown", swallow, true);
    return () => window.removeEventListener("keydown", swallow, true);
  }, []);

  let status: string | undefined;
  if (result === "failed" && state) status = failureText(state.failed);
  else if (result === "good") status = t("Tudo certo");
  else if (!result && state && state.total > 0 && state.done < state.total) {
    status =
      state.total === 1
        ? t("Sincronizando {store}", { store: STORE_NAME[state.only] })
        : t("Sincronizando {n} de {m}", { n: position(state.done, state.total), m: state.total });
  }
  const text = [updated && t("Atualizada para a versão {version}", { version: updated }), status].filter(Boolean).join(". ");
  const fraction = result ? 1 : state && state.total > 0 ? state.done / state.total : 0;
  const size = "text-5xl [font-weight:max(600,var(--title-weight))]";

  return (
    <div className={`opening fixed inset-0 z-50 flex items-center justify-center bg-ground ${leaving ? "opening-leaving" : ""}`}>
      <div className="opening-content flex flex-col items-center px-8 text-center">
        <span className="relative">
          <Logo className={`opening-off ${size}`} />
          <span aria-hidden="true" className={`opening-light ${result ? "" : "opening-breath"}`} style={{ opacity: fraction }}>
            <Logo className={size} />
          </span>
        </span>
        <p role="status" className={`text-narrow mt-6 min-h-6 ${result === "failed" ? "text-danger" : "text-soft"}`}>
          {text}
        </p>
        <ProgressLine fraction={fraction} className={`mt-3 w-56 ${text && state && state.total > 0 ? "" : "invisible"}`} />
      </div>
    </div>
  );
}
