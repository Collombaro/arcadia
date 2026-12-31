import { useCallback, useEffect, useRef, useState } from "react";
import { LoginNotice, UnreadNotice } from "./components/LoginNotice";
import { NoticeBar } from "./components/NoticeBar";
import { NotePrompt } from "./components/NotePrompt";
import { Opening, openingPending } from "./components/Opening";
import { PrNotice, usePr } from "./components/PrNotice";
import { TopBar, type View } from "./components/TopBar";
import { UpdateNotice } from "./components/UpdateNotice";
import { api, onLibraryChanged, type Filters, type Settings, type Theme } from "./lib/api";
import { forgetUpdated, keep, load, openedVersion } from "./lib/saved";
import { applyTheme, storedTheme } from "./lib/theme";
import { useQuery } from "./lib/useQuery";
import { DownloadsPage } from "./pages/DownloadsPage";
import { DuplicatesPage } from "./pages/DuplicatesPage";
import { IntegrationsPage } from "./pages/IntegrationsPage";
import { LibraryPage, NO_FILTERS } from "./pages/LibraryPage";
import { ReportPage } from "./pages/ReportPage";
import { SettingsPage } from "./pages/SettingsPage";
import { StatsPage } from "./pages/StatsPage";
import { Vitrine } from "./components/Vitrine";
import { InstallersPage } from "./pages/InstallersPage";
import { KeysPage } from "./pages/KeysPage";
import { OwnedPage } from "./pages/OwnedPage";
import { PullRequestsPage } from "./pages/PullRequestsPage";
import { WelcomePage } from "./pages/WelcomePage";

/** Onde a pessoa estava, para recarregar a tela não perder a página nem a busca. */
const PLACE = "lugar";
/** A aba da biblioteca e os filtros, que valem também depois de fechar o app. */
const LIBRARY = "biblioteca";

function lastPlace(): { view: View; search: string; filters: Filters } {
  const library = load(LIBRARY, { view: { page: "library", store: null } as View, filters: NO_FILTERS });
  const start = { view: library.view, search: "", filters: { ...NO_FILTERS, ...library.filters } };
  try {
    const saved = JSON.parse(window.sessionStorage.getItem(PLACE) ?? "{}");
    return { ...start, ...saved, filters: { ...start.filters, ...saved.filters } };
  } catch {
    return start;
  }
}

export default function App() {
  const [place] = useState(lastPlace);
  const [view, setView] = useState<View>(place.view);
  const [search, setSearch] = useState(place.search);
  const [filters, setFilters] = useState<Filters>(place.filters);
  useEffect(
    () => window.sessionStorage.setItem(PLACE, JSON.stringify({ view, search, filters })),
    [view, search, filters],
  );
  // Fechado em outra página, o app abre na última aba da biblioteca.
  const tab = useRef(view.page === "library" ? view : load(LIBRARY, { view }).view);
  useEffect(() => {
    if (view.page === "library") tab.current = view;
    keep(LIBRARY, { view: tab.current, filters });
  }, [view, filters]);
  const summary = useQuery(api.librarySummary);
  const pr = usePr();
  /** A tela de abertura. "leaving": ela já está saindo, e tudo atrás pode montar. */
  const [opening, setOpening] = useState<"waiting" | "leaving" | "done">(() => (openingPending() ? "waiting" : "done"));
  const waiting = opening === "waiting";
  const [updated, setUpdated] = useState<string>();
  useEffect(() => {
    api.appInfo().then(
      (info) => setUpdated(openedVersion(info.version)),
      () => {},
    );
  }, []);
  const [revision, setRevision] = useState(0);
  const [attention, setAttention] = useState({ removed: 0, keys: 0 });
  const [settings, setSettings] = useState<Settings>({ cardSize: "medium", theme: "grafite", layout: "palco", noScreenshots: false, noBackups: false, noUpdateCheck: false, currency: "", discordStatus: false });
  const [settingsError, setSettingsError] = useState<string>();
  /** O jogo que outra tela pediu para abrir. */
  const [opened, setOpened] = useState<{ id: number }>();
  const [controller, setController] = useState(false);
  /** A primeira abertura guiada. Decidida uma vez: conectar uma loja não a encerra. */
  const [welcome, setWelcome] = useState<boolean>();
  const loaded = summary.data;
  if (loaded && welcome === undefined) setWelcome(!loaded.stores.some((s) => s.connected));

  /** Até lá, `settings` tem o padrão, que não é a escolha da pessoa. */
  const [settingsLoaded, setSettingsLoaded] = useState(false);
  const [themes, setThemes] = useState<Theme[]>();
  useEffect(() => {
    api.getSettings().then(
      (saved) => {
        setSettings(saved);
        setSettingsLoaded(true);
      },
      (e) => setSettingsError(String(e)),
    );
    api.themes().then(setThemes, (e) => setSettingsError(String(e)));
  }, []);

  const theme = settingsLoaded ? themes?.find((item) => item.id === settings.theme) : undefined;
  useEffect(() => {
    if (theme) applyTheme(theme);
  }, [theme]);
  const [storedScene] = useState(() => storedTheme().scene);
  const scene = theme ? theme.scene : storedScene;

  const { reload } = summary;
  const refresh = useCallback(() => {
    reload();
    setRevision((n) => n + 1);
  }, [reload]);
  useEffect(() => onLibraryChanged(refresh), [refresh]);

  // F5 busca as novidades das lojas, sem recarregar a tela.
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (e.key !== "F5" && !(e.ctrlKey && e.key.toLowerCase() === "r")) return;
      e.preventDefault();
      if (!e.repeat) void api.syncLibrary(null).catch(() => {});
    };
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  }, []);

  // O "Atualizar" do botão direito não passa pelo teclado: o WebView recarrega a tela.
  // Quem escolhe isso espera o mesmo que o F5, então a busca começa depois da recarga.
  useEffect(() => {
    const [page] = performance.getEntriesByType("navigation") as PerformanceNavigationTiming[];
    if (page?.type === "reload") void api.syncLibrary(null).catch(() => {});
  }, []);

  useEffect(() => {
    Promise.all([api.removed(), api.keys()]).then(
      ([removed, keys]) =>
        setAttention({
          removed: removed.filter((item) => !item.seen).length,
          keys: keys.filter((key) => key.expiring).length,
        }),
      () => {},
    );
  }, [revision, view.page]);

  // A aba de uma loja desconectada some.
  const store = view.page === "library" ? view.store : null;
  const gone = summary.data?.stores.some((s) => s.store === store && !s.connected);
  const emptied = view.page === "library" && view.family && summary.data?.family === null;
  useEffect(() => {
    if (gone) setView({ page: "library", store: null });
    else if (emptied) setView({ page: "library", store: "steam" });
  }, [gone, emptied]);

  // A página guardada pode não existir nesta Arcádia.
  const unavailable = view.page === "pulls" && pr.state?.available === false;
  useEffect(() => {
    if (unavailable) setView({ page: "library", store: null });
  }, [unavailable]);

  async function changeSettings(next: Settings) {
    const previous = settings;
    setSettings(next);
    try {
      await api.saveSettings(next);
      // Se a leitura inicial falhou, a escolha feita agora ainda precisa valer.
      setSettingsLoaded(true);
      setSettingsError(undefined);
    } catch (e) {
      setSettings(previous);
      setSettingsError(String(e));
    }
  }

  function changeSearch(text: string) {
    setSearch(text);
    if (view.page !== "library") setView({ page: "library", store: null });
  }

  /** Outra aba começa sem a busca da anterior. */
  function navigate(next: View) {
    if (next.page !== "library" || view.page !== "library" || next.store !== view.store) setSearch("");
    setOpened(undefined);
    setView(next);
  }

  /** Vai para a biblioteca com este jogo aberto. */
  function openGame(id: number) {
    // Sem filtros, para o jogo aparecer; a ordem fica.
    setFilters({ ...NO_FILTERS, sort: filters.sort });
    navigate({ page: "library", store: null });
    setOpened({ id });
  }

  const side = ["estante", "mesa", "painel"].includes(settings.layout);
  // Sem jogos, a Vitrine não tem o que mostrar: vale a tela de boas-vindas.
  const family = view.page === "library" && !!view.family;
  const vitrine = settings.layout === "vitrine" && !family && (summary.data?.total ?? 0) > 0;

  return (
    <>
    <div inert={opening !== "done"} className={`flex h-full ${side ? "" : "flex-col"} ${scene ? `scene-${scene}` : ""}`}>
      <TopBar
        side={side}
        onController={() => setController(true)}
        view={view}
        onNavigate={navigate}
        summary={summary.data}
        searchable={view.page === "library" && !welcome && (summary.data?.total ?? 0) > 0}
        search={search}
        onSearch={changeSearch}
        attention={attention}
        testing={!!pr.state?.available}
      />
      <div className="flex min-h-0 min-w-0 flex-1 flex-col">
      {!welcome && (
        <UpdateNotice
          updated={updated}
          onCloseUpdated={() => {
            forgetUpdated();
            setUpdated(undefined);
          }}
        />
      )}
      <PrNotice state={pr.state} reload={pr.reload} />
      {!welcome && <LoginNotice stores={summary.data?.stores ?? []} />}
      {!welcome && (
        <UnreadNotice
          stores={summary.data?.stores ?? []}
          onGames={(store) => navigate({ page: "library", store })}
          onReport={() => navigate({ page: "report" })}
        />
      )}
      <main key={view.page} className="min-h-0 flex-1 overflow-x-hidden overflow-y-auto">
        {view.page === "library" && vitrine && !waiting && !welcome && !search && !opened && !controller && (
          <Vitrine
            scene={theme?.scene ?? null}
            revision={revision}
            summary={summary.data}
            chosen={view.store}
            onChoose={(store) => navigate({ page: "library", store })}
          />
        )}
        {view.page === "library" && welcome && summary.data && (
          <WelcomePage summary={summary.data} onDone={() => setWelcome(false)} />
        )}
        {view.page === "library" && !welcome && !(vitrine && !search && !opened) && (
          <LibraryPage
            layout={settings.layout === "vitrine" ? "palco" : settings.layout}
            onNavigate={(page) => navigate({ page })}
            onSearchIn={(store) => setView({ page: "library", store })}
            store={view.store}
            family={family}
            opened={opened}
            search={search}
            filters={filters}
            onFilter={setFilters}
            revision={revision}
            summary={summary.data}
            cardSize={settings.cardSize}
            onConnect={() => setWelcome(true)}
          />
        )}
        {view.page === "duplicates" && (
          <DuplicatesPage revision={revision} onOpen={openGame} />
        )}
        {view.page === "downloads" && <DownloadsPage onOpen={openGame} />}
        {view.page === "stats" && <StatsPage
            revision={revision}
            onOpen={openGame}
            currency={settings.currency}
            onCurrency={(currency) => void changeSettings({ ...settings, currency })}
          />}
        {view.page === "owned" && <OwnedPage onOpen={openGame} />}
        {view.page === "keys" && <KeysPage />}
        {view.page === "installers" && <InstallersPage />}
        {view.page === "integrations" && (
          <IntegrationsPage summary={summary.data} error={summary.error} revision={revision} />
        )}
        {view.page === "settings" && (
          <SettingsPage
            settings={settings}
            onChange={changeSettings}
            error={settingsError}
            onReport={() => setView({ page: "report" })}
          />
        )}
        {view.page === "report" && <ReportPage />}
        {view.page === "pulls" && pr.state?.available && <PullRequestsPage state={pr.state} reload={pr.reload} />}
      </main>
      <NoticeBar />
      {/* Uma janela modal ficaria por cima da abertura. */}
      {!waiting && <NotePrompt />}
      </div>
      {controller && (
        <Vitrine
          scene={theme?.scene ?? null}
          revision={revision}
          summary={summary.data}
          onExit={() => setController(false)}
        />
      )}
    </div>
    {opening !== "done" && (
      <Opening
        updated={updated}
        onFinished={refresh}
        onLeaving={() => setOpening("leaving")}
        onDone={() => setOpening("done")}
      />
    )}
    </>
  );
}
