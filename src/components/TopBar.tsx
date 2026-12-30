import { Search } from "lucide-react";
import { Fragment, useEffect, useRef, useState, type ReactNode } from "react";
import type { Download, LibrarySummary, Store } from "../lib/api";
import { useDownloads } from "../lib/downloads";
import { STORE_NAME } from "../lib/stores";
import { t } from "../lib/i18n";
import { Logo } from "./Logo";
import { ProgressLine, SyncPercent, syncText, useSyncIndicator } from "./SyncIndicator";

export type View =
  | { page: "library"; store: Store | null; family?: boolean }
  | { page: "duplicates" }
  | { page: "downloads" }
  | { page: "owned" }
  | { page: "keys" }
  | { page: "installers" }
  | { page: "stats" }
  | { page: "integrations" }
  | { page: "settings" }
  | { page: "pulls" }
  | { page: "report" };

/** O que pede a atenção da pessoa. */
export interface Attention {
  /** Jogos que saíram de uma loja e ela ainda não viu. */
  removed: number;
  /** Chaves para vencer. */
  keys: number;
}

interface Props {
  view: View;
  onNavigate: (view: View) => void;
  summary?: LibrarySummary;
  /** Só as telas da biblioteca têm o que buscar. */
  searchable: boolean;
  search: string;
  onSearch: (text: string) => void;
  attention: Attention;
  /** Na lateral, nos layouts Estante, Mesa e Painel. */
  side: boolean;
  onController: () => void;
  /** Só a Arcádia Teste testa PRs. */
  testing: boolean;
}

export function TopBar({ view, onNavigate, summary, searchable, search, onSearch, attention, side, onController, testing }: Props) {
  const family = view.page === "library" && !!view.family;
  const store = view.page === "library" ? view.store : undefined;
  const downloads = useDownloads(progressLabel);
  const sync = useSyncIndicator(summary);
  const syncLabel = sync && syncText(sync);
  // Os jogos da Família Steam ficam dentro da aba da Steam.
  const steam = summary?.stores.find((s) => s.store === "steam");
  const options: [string, number, boolean][] | false = store === "steam" &&
    !!steam &&
    typeof summary?.family === "number" && [
      [t("Meus jogos"), steam.games, false],
      [t("Família"), summary.family, true],
    ];
  const links =
    options &&
    options.map(([label, count, value]) => (
      <button
        key={label}
        type="button"
        aria-current={family === value ? "page" : undefined}
        onClick={() => onNavigate({ page: "library", store: "steam", family: value })}
        className={`shrink-0 whitespace-nowrap ${family === value ? "text-ink" : "text-soft hover:text-ink"}`}
      >
        {label} <span className="text-narrow text-soft">{count}</span>
      </button>
    ));
  return (
    <>
      <header
        className={
          side
            ? "relative flex w-48 shrink-0 flex-col items-stretch gap-5 overflow-y-auto border-r border-line px-5 py-5 [background:var(--sheet-fill)] [--tab-inset:0px]"
            : "bar relative flex h-14 shrink-0 items-stretch gap-x-3 px-4 text-sm [--tab-inset:calc(50%-16px)] 2xl:gap-x-5 2xl:px-8 2xl:text-base"
        }
      >
        <Logo className={`text-lg [font-weight:max(600,var(--title-weight))] ${side ? "" : "self-center"}`} />

        {/* Só as lojas conectadas viram aba; as outras ficam em Integrações. */}
        <nav
          aria-label={t("Lojas")}
          className={side ? "order-2 flex flex-col items-start gap-1" : "-mx-2 flex min-w-0 gap-4 overflow-x-auto px-2"}
        >
          <Tab active={store === null} onClick={() => onNavigate({ page: "library", store: null })}>
            {t("Todos")}
          </Tab>
          {summary?.stores
            .filter((s) => s.connected)
            .map(({ store: id }) => (
              <Fragment key={id}>
                <Tab active={store === id} onClick={() => onNavigate({ page: "library", store: id })}>
                  {STORE_NAME[id]}
                </Tab>
                {id === "steam" && side && links && (
                  <div className="mb-1 flex flex-col items-start gap-1 border-l border-line pl-3">{links}</div>
                )}
              </Fragment>
            ))}
        </nav>

        {/* Na lateral o lugar dela fica guardado, para as abas não mudarem de altura. */}
        {side && !searchable && <div className="order-1 h-[33px] shrink-0" />}
        {searchable && (
        <label
          className={`box-field flex items-center gap-2 px-2.5 py-1 text-soft [--field-focus:var(--raised)] [--field-place:var(--panel)] ${
            side ? "order-1" : "ml-auto w-56 min-w-24 shrink-[100] self-center"
          }`}
        >
          <Search className="size-4 shrink-0" strokeWidth={1.75} />
          <input
            type="search"
            value={search}
            onChange={(e) => onSearch(e.target.value)}
            placeholder={t("Buscar jogo")}
            aria-label={t("Buscar jogo")}
            spellCheck={false}
            className="min-w-0 flex-1 bg-transparent text-ink outline-none placeholder:text-soft"
          />
        </label>
        )}
        <nav
          aria-label="App"
          className={side ? "order-3 mt-auto flex flex-col items-start gap-1" : `flex gap-3 2xl:gap-4 ${searchable ? "" : "ml-auto"}`}
        >
          {sync && (
            <button
              type="button"
              onClick={() => onNavigate({ page: "integrations" })}
              title={syncLabel}
              className={`text-narrow truncate ${side ? "max-w-full text-left text-sm" : "min-w-0 self-center max-[1149px]:max-w-48"} ${
                sync.kind === "failed" ? "text-danger" : "text-ink"
              }`}
            >
              {sync.kind === "syncing" ? <SyncPercent store={sync.store} fraction={sync.fraction} /> : syncLabel}
            </button>
          )}
          {summary && summary.total > 0 && (
            <Tab
              active={view.page === "downloads"}
              collapses={!side}
              onClick={() => onNavigate({ page: "downloads" })}
            >
              {downloads}
            </Tab>
          )}
          {summary && summary.total > 0 && (
            <Tab active={false} collapses={!side} onClick={onController}>
              {t("Modo controle")}
            </Tab>
          )}
          <ProfileMenu
            view={view}
            onNavigate={onNavigate}
            hasGames={!!summary && summary.total > 0}
            attention={attention}
            side={side}
            downloads={downloads}
            onController={onController}
            testing={testing}
          />
        </nav>
        {/* Fora do botão, para o leitor de tela ouvir mesmo quando ele acabou de aparecer. */}
        <span role="status" className="sr-only">
          {syncLabel}
        </span>
        {sync?.kind === "syncing" && <ProgressLine fraction={sync.fraction} className="absolute inset-x-0 bottom-0" />}
      </header>
      {!side && links && (
        <nav aria-label="Steam" className="bar flex h-10 shrink-0 items-center gap-5 border-t border-line px-4 text-sm 2xl:px-8">
          {links}
        </nav>
      )}
    </>
  );
}

/** "Downloads 43%": dá para acompanhar de qualquer tela. */
function progressLabel(list: Download[]): string {
  const running = list.find((item) => item.state === "running");
  if (running) return running.progress > 0 ? `Downloads ${Math.floor(running.progress * 100)}%` : "Downloads…";
  return list.some((item) => item.state === "failed") ? t("Downloads (falhou)") : "Downloads";
}

/** Só aparece com a janela estreita, no lugar das abas que saíram. */
const NARROW = "min-[1150px]:hidden";

/** Tudo o que é da pessoa fica num menu só, para a barra ficar com as lojas. */
function ProfileMenu(props: {
  view: View;
  onNavigate: (view: View) => void;
  hasGames: boolean;
  attention: Attention;
  side: boolean;
  downloads: string;
  onController: () => void;
  testing: boolean;
}) {
  const [open, setOpen] = useState(false);
  const box = useRef<HTMLDivElement>(null);

  // Fecha com um clique fora ou com Esc.
  useEffect(() => {
    if (!open) return;
    const click = (e: MouseEvent) => {
      if (!box.current?.contains(e.target as Node)) setOpen(false);
    };
    const key = (e: KeyboardEvent) => e.key === "Escape" && setOpen(false);
    document.addEventListener("mousedown", click);
    document.addEventListener("keydown", key);
    return () => {
      document.removeEventListener("mousedown", click);
      document.removeEventListener("keydown", key);
    };
  }, [open]);

  const { removed, keys } = props.attention;
  const counted = (label: string, count: number) => (count > 0 ? `${label} (${count})` : label);
  const items: [Exclude<View["page"], "library">, string][] = [
    ...(props.hasGames
      ? ([
          ["stats", t("Estatísticas")],
          ["owned", t("Já tenho este jogo?")],
          ["duplicates", t("Duplicados")],
          ["keys", counted(t("Chaves guardadas"), keys)],
          ["installers", t("Instaladores da GOG")],
        ] as [Exclude<View["page"], "library">, string][])
      : []),
    ["integrations", counted(t("Integrações"), removed)],
    ["settings", t("Configurações")],
    ...(props.testing ? ([["pulls", t("Testar um PR")]] as [Exclude<View["page"], "library">, string][]) : []),
    ["report", t("Relatar um problema")],
  ];
  const inside = items.some(([page]) => page === props.view.page);

  return (
    <div ref={box} className={`relative flex ${props.side ? "flex-col-reverse items-start gap-2" : "items-stretch"}`}>
      <Tab active={inside} expanded={open} onClick={() => setOpen(!open)}>
        {props.side || !props.hasGames ? (
          counted(t("Perfil"), removed + keys)
        ) : (
          <>
            <span className={NARROW}>{props.downloads === "Downloads" ? t("Menu") : `${t("Menu")}, ${props.downloads}`}</span>
            <span className="max-[1149px]:hidden">{counted(t("Perfil"), removed + keys)}</span>
          </>
        )}
      </Tab>
      {open && (
        <ul
          className={
            props.side
              ? "flex flex-col items-start gap-1 border-l border-line pl-3"
              : "popover absolute top-full right-0 z-20 min-w-48 px-[min(var(--popover-radius),5px)] py-1"
          }
        >
          {!props.side && props.hasGames && (
            <>
              {(
                [
                  [props.downloads, () => props.onNavigate({ page: "downloads" })],
                  [t("Modo controle"), props.onController],
                ] as [string, () => void][]
              ).map(([label, go]) => (
                <li key={label} className={NARROW}>
                  <button
                    type="button"
                    onClick={() => {
                      setOpen(false);
                      go();
                    }}
                    className="block w-full rounded-(--control-radius) px-4 py-1.5 text-left whitespace-nowrap text-soft hover:bg-raised hover:text-ink"
                  >
                    {label}
                  </button>
                </li>
              ))}
            </>
          )}
          {items.map(([page, label]) => (
            <li key={page}>
              <button
                type="button"
                aria-current={props.view.page === page ? "page" : undefined}
                onClick={() => {
                  setOpen(false);
                  props.onNavigate({ page });
                }}
                className={`whitespace-nowrap ${
                  props.side ? "" : "block w-full rounded-(--control-radius) px-4 py-1.5 text-left hover:bg-raised"
                } ${props.view.page === page ? "text-ink" : "text-soft hover:text-ink"}`}
              >
                {label}
              </button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

function Tab(props: { active: boolean; expanded?: boolean; /** Sai da barra com a janela estreita. */ collapses?: boolean; onClick: () => void; children: ReactNode }) {
  return (
    <button
      type="button"
      onClick={props.onClick}
      aria-current={props.active ? "page" : undefined}
      aria-expanded={props.expanded}
      className={`-mx-1 shrink-0 whitespace-nowrap border-y-2 border-t-transparent px-1 -outline-offset-2 ${props.collapses ? "max-[1149px]:hidden" : ""} ${props.active || props.expanded ? "tab-glass" : ""} ${
        props.active ? "border-b-(--tab-mark) text-ink" : "border-b-transparent text-soft hover:text-ink"
      }`}
    >
      {props.children}
    </button>
  );
}
