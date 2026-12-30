import { ChevronLeft } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { api, type Dlc, type Game, type LaunchCopy, type Store, type Version } from "../lib/api";
import { resized } from "../lib/art";
import { copyStores, installedLabel, isInstalled, lastPlayed, playtime } from "../lib/format";
import { t } from "../lib/i18n";
import { tell } from "../lib/notice";
import { STORE_NAME } from "../lib/stores";
import { useGameAction } from "../lib/useGameAction";
import { useHasMods } from "../lib/useHasMods";
import { AchievementsPanel } from "./AchievementsPanel";
import { Art } from "./Art";
import { CoverPicker } from "./CoverPicker";
import { CancelQuestion, Drives } from "./Drives";
import { MakeRoom } from "./MakeRoom";
import { ManageWindow, type Section } from "./ManageWindow";
import { MemoryPanel } from "./MemoryPanel";
import { ModsPanel } from "./ModsPanel";
import { Menu, type MenuItem } from "./Menu";
import { NewsPanel } from "./NewsPanel";
import { ErrorText, Fixable, TextButton } from "./Page";
import { RequirementsPanel } from "./RequirementsPanel";
import { Versions } from "./Versions";

/** O que abre embaixo do destaque. Só um por vez. */
type Panel = "achievements" | "mods" | "news" | "requirements";

/** As lojas que informam conquistas. */
const ACHIEVEMENTS = new Set<Store>(["steam", "gog", "epic"]);

interface Props {
  game: Game;
  /** A aba de uma loja: tudo vale para a cópia dela, sem perguntar. */
  store: Store | null;
  /** Muda quando a biblioteca muda no banco. */
  revision: number;
  /** Recebe o jogo que ficou depois de juntar dois. */
  onJoined: (id: number) => void;
  /** Volta para onde a pessoa estava na lista. */
  onBack?: () => void;
  /** Imagem em cima e texto embaixo, para a coluna estreita da Mesa. */
  stacked?: boolean;
}

export function Hero({ game, store, revision, onJoined, onBack, stacked }: Props) {
  const [versions, setVersions] = useState<Version[]>([]);
  const [chosen, setChosen] = useState<number>();
  const [copies, setCopies] = useState<LaunchCopy[]>();
  const [covering, setCovering] = useState(false);
  const [managing, setManaging] = useState<Section>();
  const [writing, setWriting] = useState(false);
  const [dlcs, setDlcs] = useState<Dlc[]>([]);
  const [error, setError] = useState<string>();
  const [panel, setPanel] = useState<Panel>();
  const toggle = (next: Panel) => setPanel((open) => (open === next ? undefined : next));

  const several = game.versions + game.hiddenVersions > 1;
  useEffect(() => {
    if (!several) return setVersions([]);
    let current = true;
    api.gameVersions(game.id).then(
      (list) => {
        if (!current) return;
        const here = list
          .filter((version) => !store || version.copies.some((copy) => copy.store === store))
          .map((version) => ({ ...version, copies: version.copies.filter((copy) => !store || copy.store === store) }));
        setVersions(here);
      },
      (e) => current && setError(String(e)),
    );
    return () => {
      current = false;
    };
  }, [game.id, store, several, revision]);

  const loadCopies = useCallback(
    () => api.gameCopies(game.id).then((list) => list.filter((copy) => !store || copy.store === store)),
    [game.id, store],
  );
  useEffect(() => {
    let current = true;
    const read = () =>
      void loadCopies().then(
        (list) => current && setCopies(list),
        (e) => current && setError(String(e)),
      );
    read();
    // A pasta pode ter saído do lugar enquanto a pessoa estava em outra janela.
    window.addEventListener("focus", read);
    return () => {
      current = false;
      window.removeEventListener("focus", read);
    };
  }, [loadCopies, revision]);

  useEffect(() => {
    let current = true;
    api.gameDlcs(game.id).then(
      (list) => current && setDlcs(list.filter((dlc) => !store || dlc.store === store)),
      () => {},
    );
    return () => {
      current = false;
    };
  }, [game.id, store, revision]);

  function run(action: () => Promise<unknown>) {
    setError(undefined);
    action().catch((e) => setError(String(e)));
  }

  const picked = versions.find((v) => v.id === chosen);
  const active = picked ?? versions.find((v) => v.id === game.versionId);
  // Sem uma versão escolhida, valem os números do jogo todo.
  const shown = picked ?? game;
  const target = active ?? game;
  // A preferida vem primeiro; escolher uma versão restringe às cópias dela.
  const own = picked ? copies?.filter((c) => target.copies.some((t) => t.id === c.copyId)) : copies;
  const action = useGameAction({ game, store, copies: own });
  const family = own?.reduce((most, c) => Math.max(most, c.family), 0) ?? 0;

  async function join(other: Game) {
    // Para desfazer é preciso saber o que o outro jogo tinha.
    const theirs = other.versions + other.hiddenVersions > 1 ? await api.gameVersions(other.id) : [{ id: other.versionId }];
    const id = await api.joinGames(game.versionId, other.versionId);
    setManaging(undefined);
    if (id !== null) onJoined(id);
    tell({
      message: t("{outro} agora é uma versão de {title}.", { outro: other.title, title: game.title }),
      undo: async () => {
        for (const version of theirs) await api.splitVersion(version.id);
        for (const version of theirs.slice(1)) await api.joinGames(theirs[0].id, version.id);
      },
    });
  }

  function split(version: Version) {
    const rest = versions.find((other) => other.id !== version.id);
    run(async () => {
      await api.splitVersion(version.id);
      setChosen(undefined);
      tell({
        message: t("{title} voltou a ser um jogo à parte.", { title: version.title }),
        undo: rest && (() => api.joinGames(rest.id, version.id)),
      });
    });
  }

  const hide = (value: boolean) =>
    run(async () => {
      await api.setHidden(game.id, value);
      if (value) {
        tell({
          message: t("{title} saiu das listas. Ele continua no filtro Ocultos.", { title: game.title }),
          undo: () => api.setHidden(game.id, false),
        });
      }
    });

  // Sem mods, o caminho para procurar um fica no menu.
  const hasMods = useHasMods(game.id, revision);
  const more: MenuItem[] = [
    { label: t("Requisitos"), run: () => toggle("requirements") },
    ...(isInstalled(game) && !hasMods ? [{ label: "Mods", run: () => toggle("mods") }] : []),
    ...(dlcs.length ? [{ label: t("Conteúdo adicional ({length})", { length: dlcs.length }), run: () => setManaging("extras") }] : []),
    { label: t("Escrever uma nota"), run: () => setWriting(true) },
    { label: t("Trocar capa"), run: () => setCovering(true) },
    { label: game.hidden ? t("Mostrar na biblioteca") : t("Ocultar da biblioteca"), run: () => hide(!game.hidden) },
  ];
  const hasAchievements = own?.some((copy) => ACHIEVEMENTS.has(copy.store)) ?? false;

  return (
    <>
      <section
        aria-label={t("Em destaque")}
        className={
          stacked
            ? "panel mx-(--inset) mb-(--inset) flex flex-col-reverse"
            : "panel mx-(--inset) mb-(--inset) grid min-h-[max(20rem,min(48vh,34rem))] grid-cols-[minmax(20rem,2fr)_3fr] max-[900px]:grid-cols-[minmax(20rem,1fr)_1fr]"
        }
      >
        <div className="relative flex min-w-0 flex-col justify-end px-8 pt-12 pb-7">
          {onBack && (
            <span className="absolute top-3 left-8 flex items-center text-sm">
              <ChevronLeft aria-hidden="true" className="-ml-1 size-4" strokeWidth={1.75} />
              <TextButton onClick={onBack}>{t("Voltar para a lista")}</TextButton>
            </span>
          )}
          <h1 title={shown.title} className={`title-wide line-clamp-3 leading-[1.12] ${titleSize(shown.title)}`}>
            {shown.title}
          </h1>
          <p className="text-narrow mt-4 text-soft">
            {played(shown)}
            <br />
            {copyStores(shown)}
            {shown.releaseYear && `, ${shown.releaseYear}`}
            {isInstalled(shown) && `. ${installedLabel(shown)}`}
            {family > 0 && (
              <>
                <br />
                {family === 1
                  ? t("Da família Steam: 1 cópia")
                  : t("Da família Steam: {family} cópias", { family })}
              </>
            )}
            {game.beatMinutes !== null && (
              <>
                <br />
                {t("Para zerar: cerca de {beatMinutes}", { beatMinutes: playtime(game.beatMinutes) })}
              </>
            )}
          </p>
          {active?.kind !== "extra" && <MainAction action={action} />}
          <div className="mt-5 flex flex-wrap items-baseline gap-x-5 gap-y-1">
            <TextButton pressed={game.favorite} onClick={() => run(() => api.setFavorite(game.id, !game.favorite))}>
              {game.favorite ? t("Favorito") : t("Favoritar")}
            </TextButton>
            {hasAchievements && (
              <TextButton open={panel === "achievements"} onClick={() => toggle("achievements")}>
                {t("Conquistas")}
              </TextButton>
            )}
            {hasMods && (
              <TextButton open={panel === "mods"} onClick={() => toggle("mods")}>
                Mods
              </TextButton>
            )}
            {isInstalled(game) && (
              <TextButton open={panel === "news"} onClick={() => toggle("news")}>
                {t("O que mudou")}
              </TextButton>
            )}
            <TextButton onClick={() => setManaging("install")}>{t("Gerenciar")}</TextButton>
            <Menu label={t("Mais")} items={more} />
          </div>
          {error && (
            <div className="pt-3">
              <ErrorText>{error}</ErrorText>
            </div>
          )}
        </div>
        {/* A imagem não decide a altura: quem decide é o texto. */}
        <button
          type="button"
          aria-label={t("Trocar capa")}
          onClick={() => setCovering(true)}
          className={`group relative overflow-hidden bg-raised -outline-offset-2 ${
            stacked
              ? "h-[46vh] min-h-40 shrink-0 rounded-t-[max(0px,calc(var(--panel-radius)-1px))]"
              : "min-h-0 rounded-r-[max(0px,calc(var(--panel-radius)-1px))]"
          }`}
        >
          {/* A capa já está na memória: segura o lugar enquanto a arte grande chega. */}
          {game.coverUrl && (
            <img
              src={resized(game.coverUrl, "cover")}
              alt=""
              draggable={false}
              className="absolute inset-0 size-full scale-110 object-cover opacity-40 blur-xl"
            />
          )}
          <Art key={shown.heroUrl} first url={shown.heroUrl} size="hero" title="" className="absolute inset-0 size-full" />
          {/* Sem arte nenhuma, o convite fica à vista. */}
          <span
            aria-hidden="true"
            className={
              shown.heroUrl || game.coverUrl
                ? "absolute right-0 bottom-0 bg-ground px-3 py-1.5 text-sm opacity-0 group-hover:opacity-100 group-focus-visible:opacity-100"
                : "absolute inset-0 grid place-items-center text-soft underline underline-offset-4"
            }
          >
            {shown.heroUrl || game.coverUrl ? t("Trocar capa") : t("Escolher uma imagem")}
          </span>
        </button>
      </section>
      {action.freeing && (
        <MakeRoom copy={action.freeing.copy} download={action.freeing.download} onClose={action.closeFreeing} />
      )}
      {/* Some quando não tem nada: por isso as janelas ficam fora dela. */}
      <div className="sheet mx-(--inset) mb-(--inset) flow-root pb-(--inset) empty:hidden">
        <DlcWarning dlcs={dlcs} playStores={target.copies.map((c) => c.store)} />
        {panel === "achievements" && (
          <AchievementsPanel group={game.id} store={store} revision={revision} onClose={() => setPanel(undefined)} />
        )}
        {panel === "mods" && <ModsPanel key={game.id} group={game.id} steam={own?.some((copy) => copy.store === "steam") ?? false} onClose={() => setPanel(undefined)} />}
        {panel === "news" && (
          <NewsPanel
            key={game.id}
            group={game.id}
            title={game.title}
            store={action.target?.store ?? store}
            lastPlayedAt={game.lastPlayedAt}
            onClose={() => setPanel(undefined)}
          />
        )}
        {panel === "requirements" && (
          <RequirementsPanel group={game.id} store={action.target?.store ?? store} onClose={() => setPanel(undefined)} />
        )}
        <MemoryPanel
          group={game.id}
          version={active?.id ?? game.versionId}
          revision={revision}
          writing={writing}
          onWriting={setWriting}
        />
        {versions.length > 1 && (
          <Versions
            versions={versions}
            active={active?.id}
            onShow={(version) => setChosen(version.id)}
            onPin={(version, value) => {
              setChosen(value ? version.id : undefined);
              run(() => api.pinVersion(version.id, value));
            }}
            onSplit={split}
            onAction={run}
          />
        )}
      </div>
      {managing && (
        <ManageWindow
          game={game}
          store={store}
          copies={copies ?? []}
          dlcs={dlcs}
          start={managing}
          onClose={() => setManaging(undefined)}
          onJoin={join}
          onChanged={() => void loadCopies().then(setCopies, () => {})}
        />
      )}
      {covering && (
        <CoverPicker game={game} version={active?.id ?? game.versionId} onClose={() => setCovering(false)} />
      )}
    </>
  );
}

/** Nomes compridos ganham letra menor, para caber em duas linhas. */
function titleSize(title: string): string {
  if (title.length > 48) return "text-[clamp(1.4rem,2vw,2rem)]";
  if (title.length > 26) return "text-[clamp(1.6rem,2.7vw,2.6rem)]";
  return "text-[clamp(2rem,3.6vw,3.5rem)]";
}

function played({ lastPlayedAt, playedMinutes }: Pick<Game, "lastPlayedAt" | "playedMinutes">): string {
  const total = playedMinutes > 0 ? playtime(playedMinutes) : undefined;
  if (lastPlayedAt) {
    const when = lastPlayed(lastPlayedAt);
    return total
      ? t("Jogado {lastPlayedAt}, {playedMinutes} no total", { lastPlayedAt: when, playedMinutes: total })
      : t("Jogado {lastPlayedAt}", { lastPlayedAt: when });
  }
  return total ? t("{playedMinutes} no total", { playedMinutes: total }) : t("Ainda não jogado");
}

/** O botão principal, o estado ao lado dele e, logo embaixo, o que mais dá para fazer. */
function MainAction({ action }: { action: ReturnType<typeof useGameAction> }) {
  const { lines, failure, others, progress, cancelling, drives } = action;
  return (
    <div className="mt-6">
      <div className="flex items-center gap-4">
        <button
          type="button"
          onClick={action.press}
          disabled={action.disabled}
          className={`min-h-12 min-w-36 shrink-0 px-6 text-lg font-bold ${
            action.quiet ? "rounded-(--button-radius) bg-raised text-ink hover:brightness-125 disabled:text-soft" : "primary"
          }`}
        >
          {action.label}
        </button>
        {/* O tamanho chega depois e pode ocupar duas linhas: o lugar dele já fica guardado. */}
        <div role="status" className={`flex min-w-0 flex-col justify-center leading-snug ${action.installs ? "min-h-16" : ""}`}>
          {lines.map((line, index) => (
            <p
              key={index}
              title={line}
              className={`text-narrow ${index === 0 ? `line-clamp-3 font-medium ${action.problem ? "text-danger" : ""}` : "line-clamp-2 text-sm break-words text-soft"}`}
            >
              {line}
            </p>
          ))}
        </div>
      </div>
      {progress !== undefined && (
        <div className="mt-3 h-1 bg-line">
          <div className={`h-full ${action.problem ? "bg-danger" : "bg-accent"}`} style={{ width: `${progress * 100}%` }} />
        </div>
      )}
      {drives && <Drives folder={drives.folder} need={drives.need} moving={drives.moving} onPick={drives.pick} />}
      {cancelling ? (
        <div className="pt-3 text-sm">
          <CancelQuestion
            item={cancelling}
            onKeep={action.keep}
            onCancel={() => {
              action.keep();
              action.run(() => api.setDownload(cancelling.id, "cancelled"));
            }}
          />
        </div>
      ) : (
        others.length > 0 && (
          <div className="flex flex-wrap gap-x-5 pt-3 text-sm">
            {others.map((other) => (
              <TextButton key={other.label} disabled={action.disabled} onClick={other.run}>
                {other.label}
              </TextButton>
            ))}
          </div>
        )
      )}
      {failure && (
        <div className="-mb-4 pt-3">
          {failure.fix ? (
            <Fixable message={failure.message} label={failure.fix.label} onFix={failure.fix.run} />
          ) : (
            <ErrorText>{failure.message}</ErrorText>
          )}
        </div>
      )}
      {action.answer && <p className="pt-3 text-sm">{action.answer}</p>}
    </div>
  );
}

/** Aviso de que as DLCs estão numa loja e o botão Jogar abre o jogo por outra. */
function DlcWarning({ dlcs, playStores }: { dlcs: Dlc[]; playStores: Dlc["store"][] }) {
  const elsewhere = [...new Set(dlcs.map((d) => d.store).filter((s) => !playStores.includes(s)))];
  if (!elsewhere.length) return null;
  return (
    <p className="px-gutter pt-5 text-sm">
      {t("Atenção: há DLCs na {valor}, e este botão abre o jogo por outra loja.", { valor: elsewhere.map((s) => STORE_NAME[s]).join(t(" e na ")) })}
    </p>
  );
}
