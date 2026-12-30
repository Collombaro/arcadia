import { useState } from "react";
import { ErrorText, Page, Row, Section, TextButton } from "../components/Page";
import { api, type AppInfo, type CardSize, type Imported, type ImportSource, type Layout, type ProjectDocument, type Settings } from "../lib/api";
import { size } from "../lib/format";
import { STORE_NAME } from "../lib/stores";
import { useQuery } from "../lib/useQuery";
import { language, LANGUAGES, locale, setLanguage, t, tb } from "../lib/i18n";

const LAYOUTS: [Layout, string, string][] = [
  ["palco", t("Palco"), t("Destaque grande e fileiras.")],
  ["estante", t("Estante"), t("Abas na lateral e grade de capas.")],
  ["mesa", t("Mesa"), t("Lista rápida e página do jogo.")],
  ["vitrine", t("Vitrine"), t("Um jogo por vez, para controle.")],
  ["painel", t("Painel"), t("Resumo com repetidos, disco e chaves.")],
];
const CARD_SIZES: [CardSize, string][] = [
  ["small", t("Pequenas")],
  ["medium", t("Médias")],
  ["large", t("Grandes")],
];

type Category = "general" | "appearance" | "help" | "advanced" | "about";
const CATEGORIES: [Category, string][] = [
  ["general", t("Geral")],
  ["appearance", t("Aparência")],
  ["help", t("Ajuda")],
  ["advanced", t("Avançado")],
  ["about", t("Sobre")],
];

/** Os blocos de cada layout: posição e tamanho em porcentagem, e o quanto chamam a atenção. */
const SHAPES: Record<Layout, [left: number, top: number, width: number, height: number, tone: string][]> = {
  palco: [
    [0, 0, 100, 10, "bg-panel"],
    [0, 10, 40, 42, "bg-panel"],
    [40, 10, 60, 42, "bg-line"],
    ...[4, 28, 52, 76].map((left): [number, number, number, number, string] => [left, 60, 20, 14, "bg-raised"]),
    ...[4, 19, 34, 49, 64, 79].map((left): [number, number, number, number, string] => [left, 82, 12, 18, "bg-raised"]),
  ],
  estante: [
    [0, 0, 18, 100, "bg-panel"],
    ...[8, 40, 72].flatMap((top) =>
      [23, 38, 53, 68, 83].map((left): [number, number, number, number, string] => [left, top, 12, 26, "bg-raised"]),
    ),
  ],
  mesa: [
    [0, 0, 18, 100, "bg-panel"],
    ...[6, 19, 32, 45, 58, 71, 84].map((top): [number, number, number, number, string] => [21, top, 22, 8, "bg-raised"]),
    [47, 0, 53, 52, "bg-line"],
    [47, 52, 53, 26, "bg-panel"],
  ],
  vitrine: [
    [0, 0, 100, 10, "bg-panel"],
    [39, 18, 22, 56, "bg-line"],
    [21, 26, 15, 40, "bg-raised"],
    [64, 26, 15, 40, "bg-raised"],
    [30, 82, 40, 7, "bg-raised"],
  ],
  painel: [
    [0, 0, 18, 100, "bg-panel"],
    ...[22, 48, 74].map((left): [number, number, number, number, string] => [left, 7, 22, 16, "bg-raised"]),
    [18, 30, 33, 34, "bg-panel"],
    [51, 30, 49, 34, "bg-line"],
    ...[22, 37, 52, 67, 82].map((left): [number, number, number, number, string] => [left, 74, 12, 26, "bg-raised"]),
  ],
};

/** O desenho do layout, nas cores do tema em uso. */
function Thumbnail({ layout }: { layout: Layout }) {
  return (
    <span aria-hidden="true" className="relative block aspect-[16/10] overflow-hidden border border-line bg-ground">
      {SHAPES[layout].map(([left, top, width, height, tone], index) => (
        <span
          key={index}
          className={`absolute ${tone}`}
          style={{ left: `${left}%`, top: `${top}%`, width: `${width}%`, height: `${height}%` }}
        />
      ))}
    </span>
  );
}

interface Props {
  settings: Settings;
  onChange: (settings: Settings) => void;
  onReport: () => void;
  error?: string;
}

export function SettingsPage({ settings, onChange, error, onReport }: Props) {
  const info = useQuery(api.appInfo);
  const backups = useQuery(api.backupsSize);
  const themes = useQuery(api.themes);
  const [category, setCategory] = useState<Category>("general");

  return (
    <Page title={t("Configurações")} wide>
      <div className="flex max-w-5xl gap-6">
        <nav aria-label={t("Categorias")} className="sticky top-0 flex w-36 shrink-0 flex-col gap-1 self-start pt-8">
          {CATEGORIES.map(([value, label]) => (
            <button
              key={value}
              type="button"
              aria-current={category === value ? "page" : undefined}
              onClick={(e) => {
                setCategory(value);
                e.currentTarget.closest("main")?.scrollTo(0, 0);
              }}
              className={`control ${category === value ? "control-on" : ""}`}
            >
              {label}
            </button>
          ))}
        </nav>
        <div className="min-w-0 flex-1">
          {error && (
            <div className="pt-8">
              <ErrorText>{error}</ErrorText>
            </div>
          )}
          {/* Só escondida: desmontar perderia o andamento e o resultado de uma importação. */}
          <div hidden={category !== "general"}>
            <Section title={t("Idioma")}>
              <div role="group" aria-label={t("Idioma")} className="flex gap-6 pb-2">
                {LANGUAGES.map(({ id, name }) => (
                  <button
                    key={id}
                    type="button"
                    lang={id}
                    aria-pressed={language === id}
                    onClick={() => id !== language && setLanguage(id)}
                    className={`border-b-2 pb-1 ${language === id ? "border-accent" : "border-transparent text-soft"}`}
                  >
                    {name}
                  </button>
                ))}
              </div>
            </Section>

            <Section title={t("Onde parei?")} hint={t("Ao fechar um jogo, a Arcádia pergunta onde você parou.")}>
              <label className="flex items-center gap-3 pb-2">
                <input
                  type="checkbox"
                  checked={!settings.noScreenshots}
                  onChange={(e) => onChange({ ...settings, noScreenshots: !e.target.checked })}
                />
                {t("Guardar um print da tela do jogo durante a sessão, só no seu PC")}
              </label>
            </Section>

            <Section
              title={t("Cópia dos saves")}
              hint={t("Ao fechar um jogo, a Arcádia guarda os saves. Ficam as 5 últimas cópias de cada um.")}
            >
              <label className="flex items-center gap-3 pb-2">
                <input
                  type="checkbox"
                  checked={!settings.noBackups}
                  onChange={(e) => onChange({ ...settings, noBackups: !e.target.checked })}
                />
                {t("Copiar os saves automaticamente")}
              </label>
              <p className="text-sm text-soft">
                {t("{valor} Saves com mais de 500 MB ficam de fora.", { valor: backups.data === undefined ? t("Medindo") : t("Ocupando {data}.", { data: size(backups.data) }) })}
              </p>
            </Section>

            <ImportSection />

            <Section title="Discord">
              <label className="flex items-center gap-3 pb-2">
                <input
                  type="checkbox"
                  checked={settings.discordStatus}
                  onChange={(e) => onChange({ ...settings, discordStatus: e.target.checked })}
                />
                {t("Mostrar no meu status o jogo aberto pela Arcádia")}
              </label>
              <p className="text-sm text-soft">
                {t("Quem vê o seu perfil vê o nome do jogo e há quanto tempo ele está aberto. O Discord precisa estar aberto neste PC.")}
              </p>
            </Section>

            <Section title={t("Atualização")}>
              <label className="flex items-center gap-3 pb-2">
                <input
                  type="checkbox"
                  checked={!settings.noUpdateCheck}
                  onChange={(e) => onChange({ ...settings, noUpdateCheck: !e.target.checked })}
                />
                {t("Procurar uma versão nova ao abrir a Arcádia")}
              </label>
            </Section>
          </div>
          {category === "appearance" && (
            <>
              <Section title={t("Layout")}>
                <div role="group" aria-label={t("Layout")} className="grid grid-cols-5 gap-3 pb-2">
                  {LAYOUTS.map(([value, label, detail]) => (
                    <button
                      key={value}
                      type="button"
                      aria-pressed={settings.layout === value}
                      onClick={() => onChange({ ...settings, layout: value })}
                      className="flex flex-col justify-start text-left"
                    >
                      <Thumbnail layout={value} />
                      <span
                        className={`mt-1.5 border-t-2 pt-1 font-medium ${settings.layout === value ? "border-accent" : "border-transparent text-soft"}`}
                      >
                        {label}
                      </span>
                      <span className="text-sm text-soft">{detail}</span>
                    </button>
                  ))}
                </div>
              </Section>

              <Section title={t("Tema")}>
                <div role="group" aria-label={t("Tema")} className="grid grid-cols-4 gap-3 pb-2">
                  {themes.data?.map((theme) => (
                    <button
                      key={theme.id}
                      type="button"
                      aria-pressed={settings.theme === theme.id}
                      onClick={() => onChange({ ...settings, theme: theme.id })}
                      className="min-w-0 text-left"
                    >
                      {/* As variáveis aqui fazem a amostra usar as cores do próprio tema. */}
                      <span
                        style={theme.vars}
                        className={`flex h-14 border border-line bg-ground ${theme.scene ? `scene-${theme.scene}` : ""}`}
                      >
                        <span className="mt-auto h-5 flex-1 bg-raised" />
                        <span className="w-4 bg-accent" />
                      </span>
                      <span
                        className={`mt-1.5 block truncate border-t-2 pt-1 ${
                          settings.theme === theme.id ? "border-accent" : "border-transparent text-soft"
                        }`}
                      >
                        {theme.imported ? theme.name : tb(theme.name)}
                      </span>
                    </button>
                  ))}
                </div>
              </Section>

              <Section title={t("Capas na biblioteca")}>
                <div role="group" aria-label={t("Tamanho das capas")} className="flex gap-6 pb-2">
                  {CARD_SIZES.map(([value, label]) => (
                    <button
                      key={value}
                      type="button"
                      aria-pressed={settings.cardSize === value}
                      onClick={() => onChange({ ...settings, cardSize: value })}
                      className={`border-b-2 pb-0.5 ${
                        settings.cardSize === value
                          ? "border-accent"
                          : "border-transparent text-soft hover:text-ink"
                      }`}
                    >
                      {label}
                    </button>
                  ))}
                </div>
              </Section>
            </>
          )}
          {category === "help" && (
            <Section title={t("Ajuda")}>
              <TextButton onClick={onReport}>{t("Relatar um problema")}</TextButton>
              {info.data && (
                <p className="text-narrow pt-2 text-sm text-soft">{t("Arcádia {version}", { version: info.data.version })}</p>
              )}
            </Section>
          )}
          {category === "advanced" && <Diagnostics info={info} />}
          {category === "about" && <About info={info} />}
        </div>
      </div>
    </Page>
  );
}

const DOCUMENTS: [ProjectDocument, string][] = [
  ["privacy", t("Política de privacidade")],
  ["trademarks", t("Nome e ícone")],
  ["license", t("Licença (GPL-3.0)")],
];

/** Quem responde pela Arcádia e os documentos do projeto. */
function About({ info }: { info: ReturnType<typeof useQuery<AppInfo>> }) {
  const [failure, setFailure] = useState<string>();

  function open(document: ProjectDocument) {
    api.openDocument(document, language === "pt").then(
      () => setFailure(undefined),
      (e) => setFailure(String(e)),
    );
  }

  return (
    <Section title={t("Sobre")}>
      {info.data && <p>{t("Arcádia {version}", { version: info.data.version })}</p>}
      <p className="pb-3 text-sm text-soft">
        {t("Copyright © 2026 Collombaro. Software livre, sem vínculo com as lojas.")}
      </p>
      <div className="flex flex-wrap gap-x-6 gap-y-2 pb-2">
        {DOCUMENTS.map(([document, label]) => (
          <TextButton key={document} onClick={() => open(document)}>
            {label}
          </TextButton>
        ))}
      </div>
      <p className="text-sm text-soft">
        {t("Os documentos abrem no navegador. Os avisos de terceiros ficam na pasta onde a Arcádia está instalada.")}
      </p>
      {failure && <ErrorText>{failure}</ErrorText>}
    </Section>
  );
}

const SOURCES: [ImportSource, string][] = [
  ["steam", "Steam"],
  ["galaxy", "GOG Galaxy"],
  ["playnite", "Playnite"],
];

/** Traz coleções, favoritos e ocultos de onde a pessoa já os tinha. */
function ImportSection() {
  const [busy, setBusy] = useState<ImportSource>();
  const [done, setDone] = useState<Imported>();
  const [failure, setFailure] = useState<string>();

  function bring(source: ImportSource) {
    setBusy(source);
    setDone(undefined);
    setFailure(undefined);
    api
      .importLibrary(source)
      .then(
        (result) => setDone(result ?? undefined),
        (e) => setFailure(String(e)),
      )
      .finally(() => setBusy(undefined));
  }

  return (
    <Section
      title={t("Trazer de outro programa")}
      hint={t("Coleções, favoritos e ocultos, com horas e notas quando o programa tem. Nada do que você já marcou é desfeito.")}
    >
      <div className="flex flex-wrap gap-x-6 gap-y-2 pb-2">
        {SOURCES.map(([source, name]) => (
          <TextButton key={source} disabled={busy !== undefined} onClick={() => bring(source)}>
            {busy === source ? t("Trazendo") : name}
          </TextButton>
        ))}
      </div>
      <p className="text-sm text-soft">
        {t("Para o Playnite, exporte a biblioteca em CSV com a extensão Library Exporter Advanced e escolha o arquivo.")}
      </p>
      {done && (
        <p role="status" className="pt-2 text-sm">
          {t("{found} jogos reconhecidos. Novos: {favorites} favoritos, {hidden} ocultos, {notes} notas e horas em {hours} jogos. Coleções: {collections}.", { ...done })}
          {done.missing > 0 && ` ${t("Fora da sua biblioteca: {missing}.", { missing: done.missing })}`}
        </p>
      )}
      {failure && <ErrorText>{failure}</ErrorText>}
    </Section>
  );
}

/** Programas das lojas, logins, erros e dados. */
function Diagnostics({ info }: { info: ReturnType<typeof useQuery<AppInfo>> }) {
  const tools = useQuery(api.checkTools);
  const vault = useQuery(api.checkCredentials);
  const [folderError, setFolderError] = useState<string>();

  function openFolder() {
    api.openDataFolder().then(
      () => setFolderError(undefined),
      (e) => setFolderError(String(e)),
    );
  }

  return (
    <>
      <Section
        title={t("Ferramentas das lojas")}
        hint={t("Programas que a Arcádia usa para falar com a Epic, a GOG e a Amazon.")}
      >
        {tools.error && <ErrorText>{tools.error}</ErrorText>}
        {tools.data?.map((tool) => (
          <Row
            key={tool.name}
            label={STORE_NAME[tool.store]}
            detail={tool.error ?? tool.name}
          >
            <span className={tool.error ? "text-danger" : "text-narrow text-soft"}>
              {tool.error ? t("Com problema") : t("versão {version}", { version: tool.version })}
            </span>
          </Row>
        ))}
        <TextButton onClick={tools.reload} disabled={tools.loading}>
          {tools.loading ? t("Verificando") : t("Verificar de novo")}
        </TextButton>
      </Section>

      <Section title={t("Logins")} hint={t("Ficam no cofre do sistema, nunca no banco da biblioteca.")}>
        <Row label={t("Cofre de credenciais")} detail={vault.error}>
          <span className={vault.error ? "text-danger" : "text-soft"}>
            {vault.loading ? t("Verificando") : vault.error ? t("Com problema") : t("Funcionando")}
          </span>
        </Row>
      </Section>

      <Section title={t("Registro de erros")} hint={t("O que falhou, do mais novo para o mais antigo.")}>
        <ErrorLog />
      </Section>

      <Section title={t("Dados")}>
        <Row label={t("Banco da biblioteca")} detail={info.error ?? info.data?.databasePath}>
          <TextButton onClick={openFolder}>{t("Abrir pasta")}</TextButton>
        </Row>
        {folderError && <ErrorText>{folderError}</ErrorText>}
        {info.data && (
          <p className="text-narrow text-sm text-soft">
            {t("Arcádia {version}, banco versão {schemaVersion}", { version: info.data.version, schemaVersion: info.data.schemaVersion })}
          </p>
        )}
      </Section>
    </>
  );
}

/** O arquivo guarda a hora em UTC. Aqui vale a do relógio da pessoa. */
const localTimes = (log: string) =>
  log.replace(/^(\S+) (\S+Z)/gm, (_, day, time) => new Date(`${day}T${time}`).toLocaleString(locale));

function ErrorLog() {
  const log = useQuery(api.readLog);
  return (
    <div className="pb-2">
      {log.error && <ErrorText>{log.error}</ErrorText>}
      {log.data === "" && <p className="text-soft">{t("Nenhum erro registrado.")}</p>}
      {log.data && (
        <pre className="max-h-48 overflow-auto border border-line p-2 text-xs select-text">
          {localTimes(log.data)}
        </pre>
      )}
      <TextButton onClick={log.reload}>{t("Atualizar")}</TextButton>
    </div>
  );
}
