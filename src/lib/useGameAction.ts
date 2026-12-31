import { useEffect, useState } from "react";
import { api, onLibraryChanged, Problem, type Fix, type Game, type LaunchCopy, type Room, type Store } from "./api";
import { downloadDetail, downloadLabel, useDownload, waitingReason } from "./downloads";
import { duration, isInstalled, size } from "./format";
import { t } from "./i18n";
import { usePlaying } from "./playing";
import { STORE_NAME } from "./stores";
import { useQuery } from "./useQuery";

export const FIX_LABEL: Record<Fix, string> = {
  login: t("Entrar de novo"),
  disk: t("Trocar de disco"),
  retry: t("Tentar de novo"),
  verify: t("Conferir os arquivos"),
  reinstall: t("Instalar de novo"),
  program: t("Escolher o programa"),
  update: t("Atualizar"),
};

/** As lojas que a Arcádia instala sozinha: dá para saber a pasta e o tamanho. */
export const OWN_INSTALL = new Set<Store>(["epic", "gog", "amazon"]);

/** "C:" no Windows. */
export const driveName = (path: string) => path.replace(/[\\/]+$/, "") || path;

interface Option {
  label: string;
  run: () => void;
}

/** O jogo está em um estado por vez, e cada estado tem um botão principal. */
export interface GameAction {
  label: string;
  press: () => void;
  disabled?: boolean;
  /** Já está acontecendo: o botão deixa de chamar a atenção. */
  quiet?: boolean;
  /** Ao lado do botão: o estado e o motivo ou o próximo passo. */
  lines: string[];
  /** A primeira linha é um problema. */
  problem?: boolean;
  /** Vai baixar o jogo inteiro. */
  installs?: boolean;
  /** De 0 a 1, com algo baixando. */
  progress?: number;
  others: Option[];
}

export interface Failure {
  message: string;
  fix?: Option;
  /** O jogo abre mesmo assim: o conserto não toma o lugar de "Jogar". */
  aside?: boolean;
}

interface Options {
  game?: Game;
  store: Store | null;
  /** As cópias que valem aqui, a preferida primeiro. `undefined` enquanto carregam. */
  copies?: LaunchCopy[];
}

/** O que dá para fazer com o jogo agora. Vale para a página do jogo e para a Vitrine. */
export function useGameAction({ game, store, copies }: Options) {
  const summary = useQuery(api.librarySummary);
  const { reload } = summary;
  useEffect(() => onLibraryChanged(reload), [reload]);
  const download = useDownload(game?.id ?? 0, store);
  const open = usePlaying(game?.id ?? 0, store);
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<Failure>();
  /** O que uma ação respondeu. */
  const [answer, setAnswer] = useState<string>();
  /** A lista de discos está aberta para este jogo? */
  const [choosing, setChoosing] = useState(false);
  const [cancelling, setCancelling] = useState(false);
  /** A janela "Liberar espaço": para qual cópia, e o download parado, se há. */
  const [freeing, setFreeing] = useState<{ copy: number; download: number | null }>();
  /** Muda para medir o espaço de novo. */
  const [measure, setMeasure] = useState(0);
  const [room, setRoom] = useState<{ copy: number; room: Room | null }>();
  /** A última cópia de que a loja já disse o tamanho, ou não soube dizer. */
  const [asked, setAsked] = useState<number>();

  useEffect(() => {
    setBusy(false);
    setFailure(undefined);
    setAnswer(undefined);
    setChoosing(false);
    setCancelling(false);
    setFreeing(undefined);
  }, [game?.id]);

  const own = copies ?? [];
  const installed = own.filter((copy) => copy.installed);
  const main = installed.find((copy) => !copy.missing) ?? installed[0];
  const first = own[0];
  const target = main ?? first;
  const running = open && own.some((copy) => copy.copyId === open.copyId) ? open : undefined;
  const job = download && own.some((copy) => copy.copyId === download.copyId) ? download : undefined;

  // Os minutos passam sozinhos na tela.
  const [, tick] = useState(0);
  const counting = running?.phase === "running";
  useEffect(() => {
    if (!counting) return;
    const timer = setInterval(() => tick((n) => n + 1), 20_000);
    return () => clearInterval(timer);
  }, [counting]);

  // O tamanho vem do que já se sabe e, se a pessoa parar neste jogo, da loja.
  const wanted = !main && !job && first && OWN_INSTALL.has(first.store) ? first.copyId : undefined;
  useEffect(() => {
    if (wanted === undefined) return;
    let current = true;
    const read = () =>
      api.room(wanted).then(
        (room) => current && setRoom({ copy: wanted, room }),
        () => {},
      );
    void read();
    const timer = setTimeout(() => {
      api
        .lookUpSize(wanted)
        .then((news) => (news && current ? read() : undefined))
        .catch(() => {})
        .finally(() => current && setAsked(wanted));
    }, 1000);
    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, [wanted, measure]);

  /** Roda uma ação. O erro aparece embaixo do botão, com o conserto quando há um. */
  function run(action: () => Promise<unknown>, copy = target) {
    setBusy(true);
    setFailure(undefined);
    setAnswer(undefined);
    action()
      .then(
        (result) => typeof result === "string" && setAnswer(result),
        (e) =>
          setFailure({
            message: String(e),
            fix: e instanceof Problem && e.fix && copy ? repair(copy, e.fix) : undefined,
          }),
      )
      .finally(() => setBusy(false));
  }

  const start = (copy: LaunchCopy) => run(() => api.play(copy.copyId), copy);

  const chooseProgram = (copy: LaunchCopy) =>
    run(async () => {
      const path = await api.pickProgram();
      if (path) await api.replaceProgram(copy.copyId, path);
    }, copy);

  /** O que resolve o que impediu o jogo de abrir. */
  function repair(copy: LaunchCopy, fix: Fix): Option {
    const label = fix === "disk" ? FIX_LABEL.retry : FIX_LABEL[fix];
    const then = (action: () => Promise<unknown>) => ({ label, run: () => run(action, copy) });
    switch (fix) {
      case "login":
        return then(async () => {
          if (await api.connectStore(copy.store)) await api.play(copy.copyId);
        });
      case "verify":
      case "update":
        return then(() => api.enqueue(copy.copyId, fix));
      case "reinstall":
        return then(() => api.reinstall(copy.copyId));
      case "program":
        return { label, run: () => chooseProgram(copy) };
      default:
        return { label, run: () => start(copy) };
    }
  }

  function pickDrive(drive: string) {
    setChoosing(false);
    if (job) run(() => api.moveDownload(job.id, drive));
    else if (first) run(() => api.enqueue(first.copyId, "install", drive));
  }

  const freeUp = (copy: number, download: number | null): Option => ({
    label: t("Liberar espaço"),
    run: () => setFreeing({ copy, download }),
  });

  function state(): GameAction {
    if (!target) {
      return { label: game && isInstalled(game) ? t("Jogar") : t("Instalar"), press: () => {}, disabled: true, lines: [], others: [] };
    }
    if (running) return playing();
    // Com o jogo no PC, uma atualização que falhou não impede de jogar.
    if (job && !(main && !main.missing && job.state === "failed")) return downloading();
    if (main?.missing) return lost(main);
    return main ? ready(main) : absent(target);
  }

  function playing(): GameAction {
    const { copyId, phase, since } = running!;
    const copy = own.find((copy) => copy.copyId === copyId)!;
    if (phase === "running") {
      const seconds = Math.max(0, Date.now() / 1000 - since);
      return {
        label: t("Jogando agora"),
        press: () => start(copy),
        quiet: true,
        lines: [
          seconds < 60 ? t("Aberto há menos de 1 min") : t("Aberto há {tempo}", { tempo: duration(seconds) }),
          t("Clique para voltar ao jogo"),
        ],
        others: [],
      };
    }
    const place = copy.store === "manual" ? "" : t("Pela {nome}", { nome: STORE_NAME[copy.store] });
    return {
      label: t("Abrindo"),
      press: () => start(copy),
      quiet: true,
      disabled: phase === "calling",
      lines: [place, phase === "waiting" ? t("Nada abriu? Clique para tentar de novo") : ""].filter(Boolean),
      others: [],
    };
  }

  function downloading(): GameAction {
    const item = job!;
    const steam = item.store === "steam";
    const watch = { label: t("Ver na Steam"), run: () => run(api.openSteamDownloads) };
    const set = (state: "paused" | "queued" | "cancelled") => () => run(() => api.setDownload(item.id, state));
    const cancel = { label: t("Cancelar"), run: () => setCancelling(true) };
    const play = main && !main.missing ? [{ label: t("Jogar assim mesmo"), run: () => start(main) }] : [];
    const shared = { progress: item.progress || undefined, lines: [downloadLabel(item), downloadDetail(item)].filter(Boolean) };
    switch (item.state) {
      case "queued":
        return {
          label: steam ? watch.label : t("Tirar da fila"),
          press: steam ? watch.run : set("cancelled"),
          quiet: true,
          lines: [downloadLabel(item), waitingReason(item) ?? ""].filter(Boolean),
          others: steam ? [{ label: t("Tirar da fila"), run: set("cancelled") }] : play,
        };
      case "running":
        return {
          ...shared,
          label: steam ? watch.label : t("Pausar"),
          press: steam ? watch.run : set("paused"),
          quiet: true,
          others: steam ? play : [cancel, ...play],
        };
      case "paused":
        return {
          ...shared,
          label: steam ? watch.label : t("Continuar"),
          press: steam ? watch.run : set("queued"),
          lines: steam ? [t("Pausado na Steam"), downloadDetail(item)].filter(Boolean) : shared.lines,
          others: steam ? play : [cancel, ...play],
        };
      default: {
        const fix = item.fix ?? "retry";
        const again = { label: t("Tentar de novo"), run: set("queued") };
        // Uma atualização tem que ficar onde o jogo já está.
        const move = fix === "disk" && item.action === "install";
        const enter = {
          label: FIX_LABEL.login,
          run: () =>
            run(async () => {
              if (await api.connectStore(item.store)) await api.setDownload(item.id, "queued");
            }),
        };
        const best = move ? { label: FIX_LABEL.disk, run: () => setChoosing(!choosing) } : fix === "login" ? enter : again;
        return {
          ...shared,
          label: best.label,
          press: best.run,
          problem: true,
          lines: [
            item.missingBytes && item.folder
              ? t("Faltam {falta} no disco", { falta: size(item.missingBytes) })
              : (item.error ?? downloadLabel(item)),
            downloadDetail(item),
          ].filter(Boolean),
          others: [
            ...(move ? [freeUp(item.copyId, item.id)] : []),
            ...(best === again ? [] : [again]),
            { label: t("Remover da lista"), run: () => setCancelling(true) },
          ],
        };
      }
    }
  }

  /** A pessoa mostra onde o jogo está. */
  const locate = (copy: LaunchCopy) =>
    run(async () => {
      const path = await api.pickFolder(copy.path);
      return path ? api.importFolder(copy.copyId, path) : undefined;
    }, copy);

  function lost(copy: LaunchCopy): GameAction {
    const lines = [copy.store === "manual" ? t("Programa não encontrado") : t("Pasta não encontrada"), copy.path ?? ""].filter(Boolean);
    const gone = {
      label: t("Não está mais neste PC"),
      run: () => run(() => api.forgetInstall(copy.copyId), copy),
    };
    if (copy.store === "manual") {
      return { label: FIX_LABEL.program, press: () => chooseProgram(copy), problem: true, lines, others: [] };
    }
    if (!OWN_INSTALL.has(copy.store)) {
      return { label: t("Jogar"), press: () => start(copy), problem: true, lines, others: [gone] };
    }
    return {
      label: t("Apontar a pasta"),
      press: () => locate(copy),
      problem: true,
      lines,
      others: [{ label: FIX_LABEL.reinstall, run: () => run(() => api.reinstall(copy.copyId), copy) }, gone],
    };
  }

  function ready(copy: LaunchCopy): GameAction {
    const [warning, ...more] = copy.warnings;
    return {
      label: t("Jogar"),
      press: () => start(copy),
      lines: warning ? [warning, more.join(" ")].filter(Boolean) : [],
      others: [
        ...(copy.archived && game?.fresh
          ? [{ label: t("Restaurar os saves guardados"), run: () => run(() => api.restore(copy.copyId), copy) }]
          : []),
        ...installed
          .filter((other) => other !== copy && !other.missing)
          .map((other) => ({ label: t("Jogar pela {nome}", { nome: STORE_NAME[other.store] }), run: () => start(other) })),
      ],
    };
  }

  function absent(copy: LaunchCopy): GameAction {
    if (copy.store === "manual") return lost(copy);
    const action = install(copy);
    const unread = summary.data?.stores.some((s) => s.store === copy.store && s.unread);
    if (!unread || !OWN_INSTALL.has(copy.store)) return action;
    const line = t("Não consegui ler os instalados da {nome}. Se o jogo já está no PC, aponte a pasta.", { nome: STORE_NAME[copy.store] });
    return {
      ...action,
      lines: [...action.lines, line],
      others: [{ label: t("Apontar a pasta"), run: () => locate(copy) }, ...action.others],
    };
  }

  function install(copy: LaunchCopy): GameAction {
    const label = t("Instalar pela {nome}", { nome: STORE_NAME[copy.store] });
    const enqueue = (copy: LaunchCopy) => run(() => api.enqueue(copy.copyId, "install"), copy);
    const others = own
      .filter((other, at) => other.store !== copy.store && own.findIndex((c) => c.store === other.store) === at)
      .map((other) => ({ label: t("Instalar pela {nome}", { nome: STORE_NAME[other.store] }), run: () => enqueue(other) }));
    const action = { label, press: () => enqueue(copy), others, installs: true };
    if (copy.store === "steam") return { ...action, lines: [t("A Steam abre e pergunta onde guardar.")] };
    if (copy.store === "itch") return { ...action, lines: [t("A instalação é pelo app da itch.io.")] };

    const space = room?.copy === copy.copyId ? room.room : null;
    if (!space) return { ...action, lines: [] };
    const change = { label: FIX_LABEL.disk, run: () => setChoosing(!choosing) };
    if (!space.drive) {
      return { ...action, problem: true, lines: [t("O disco da pasta não está ligado"), space.folder], others: [change, ...others] };
    }
    const need = space.diskBytes ?? space.downloadBytes;
    const missing = need !== null && space.freeBytes !== null ? need - space.freeBytes : 0;
    const drive = driveName(space.drive);
    const free = space.freeBytes !== null ? t("{livre} livres em {disco}", { livre: size(space.freeBytes), disco: drive }) : "";
    const sizes =
      space.diskBytes && space.downloadBytes
        ? t("Ocupa {disco}, baixa {download}", { disco: size(space.diskBytes), download: size(space.downloadBytes) })
        : need
          ? t("Ocupa {disco}", { disco: size(need) })
          : asked === copy.copyId
            ? ""
            : t("Vendo o tamanho");
    if (missing > 0) {
      return {
        ...action,
        problem: true,
        lines: [t("Faltam {falta} em {disco}", { falta: size(missing), disco: drive }), sizes].filter(Boolean),
        others: [change, freeUp(copy.copyId, null), ...others],
      };
    }
    return { ...action, lines: [sizes, free].filter(Boolean) };
  }

  const action = state();
  const failed = job?.state === "failed" && main && !main.missing && !running ? job : undefined;
  const shown: Failure | undefined =
    failure ??
    (failed && {
      message: `${downloadLabel(failed)}. ${failed.error ?? ""}`,
      fix: { label: t("Tentar de novo"), run: () => run(() => api.setDownload(failed.id, "queued")) },
      aside: true,
    });

  return {
    ...action,
    disabled: action.disabled || busy,
    failure: shown,
    answer,
    target,
    /** O download que a pessoa pediu para cancelar e falta confirmar. */
    cancelling: cancelling ? job : undefined,
    keep: () => setCancelling(false),
    /** Onde escolher outro disco, quando a pessoa pediu. */
    drives: choosing ? { folder: job?.folder ?? room?.room?.folder ?? "", need: job?.diskBytes ?? job?.totalBytes ?? room?.room?.diskBytes ?? null, moving: !!job?.doneBytes, pick: pickDrive } : undefined,
    freeing,
    closeFreeing: () => {
      setFreeing(undefined);
      setMeasure((n) => n + 1);
    },
    run,
  };
}
