import { useCallback, useEffect, useState } from "react";
import { CancelQuestion, Drives } from "../components/Drives";
import { FolderField } from "../components/FolderField";
import { MakeRoom } from "../components/MakeRoom";
import { ErrorText, Page, Section, TextButton } from "../components/Page";
import { api, onDownloadsChanged, type DiskEntry, type Download, type DownloadRules } from "../lib/api";
import { clock, downloadDetail, downloadLabel, waitingReason } from "../lib/downloads";
import { lastPlayed, size } from "../lib/format";
import { t } from "../lib/i18n";
import { STORE_NAME } from "../lib/stores";
import { driveName, FIX_LABEL } from "../lib/useGameAction";
import { useQuery } from "../lib/useQuery";

const minutes = (text: string) => {
  const [h, m] = text.split(":").map(Number);
  return h * 60 + m;
};

/** O que aconteceu com um que acabou. Conferir e atualizar também têm um resultado. */
function result(item: Download): string {
  const bytes = item.doneBytes;
  switch (item.action) {
    case "install":
      return bytes ? t("Instalado, {tamanho}", { tamanho: size(bytes) }) : t("Instalado");
    case "update":
      return bytes ? t("Atualizado, baixou {tamanho}", { tamanho: size(bytes) }) : t("Já estava na versão mais nova");
    case "verify":
      return bytes ? t("Conferido: baixou de novo {tamanho} com defeito", { tamanho: size(bytes) }) : t("Conferido, está tudo certo");
  }
}

interface Props {
  onOpen: (game: number) => void;
}

export function DownloadsPage({ onOpen }: Props) {
  const { data, error, reload } = useQuery(useCallback(() => api.downloads(), []));
  useEffect(() => onDownloadsChanged(reload), [reload]);
  const [failure, setFailure] = useState<string>();
  // Fica na página: a linha pode mudar de lugar com a janela aberta.
  const [freeing, setFreeing] = useState<Download>();
  /** Muda quando a janela fecha, para medir os discos de novo. */
  const [freed, setFreed] = useState(0);
  const queue = data?.filter((item) => item.state !== "done") ?? [];
  const done = data?.filter((item) => item.state === "done") ?? [];

  function run(action: Promise<unknown>) {
    setFailure(undefined);
    action.catch((e) => setFailure(String(e)));
  }

  return (
    <Page title="Downloads">
      {(failure ?? error) && <ErrorText>{failure ?? error}</ErrorText>}
      <Section title={t("Fila")} hint={t("Um jogo por vez. Os da Steam baixam pelo programa dela e aparecem aqui.")}>
        {data && queue.length === 0 && <p className="text-soft">{t("Nada baixando agora.")}</p>}
        <ul>
          {queue.map((item) => (
            <Row key={item.id} item={item} run={run} onOpen={onOpen} onFree={() => setFreeing(item)} />
          ))}
        </ul>
      </Section>
      {done.length > 0 && (
        <Section title={t("Concluídos")}>
          <ul>
            {done.map((item) => (
              <li key={item.id} className="flex items-baseline justify-between gap-6 border-t border-line py-2 first:border-t-0 first:pt-0">
                <span className="min-w-0">
                  <span className="block truncate font-medium">
                    <TextButton onClick={() => onOpen(item.game)}>{item.title}</TextButton>
                  </span>
                  <span className="text-narrow block text-sm text-soft">
                    {result(item)}
                    {t(", pela {nome}", { nome: STORE_NAME[item.store] })}
                  </span>
                </span>
                <TextButton onClick={() => run(api.play(item.copyId))}>{t("Jogar")}</TextButton>
              </li>
            ))}
          </ul>
          <p className="pt-2">
            <TextButton onClick={() => run(api.clearDownloads())}>{t("Limpar a lista")}</TextButton>
          </p>
        </Section>
      )}
      <Rules />
      <Folders />
      {/* O que acabou de baixar ou de sair muda o espaço. */}
      <DiskSection key={`${freed} ${done.map((item) => item.id).join()}`} onOpen={onOpen} />
      {freeing && (
        <MakeRoom
          copy={freeing.copyId}
          download={freeing.id}
          onClose={() => {
            setFreeing(undefined);
            setFreed((n) => n + 1);
            reload();
          }}
        />
      )}
    </Page>
  );
}

interface RowProps extends Props {
  item: Download;
  run: (action: Promise<unknown>) => void;
  /** Abre "Liberar espaço" para este download. */
  onFree: () => void;
}

/** Um download: o que está acontecendo, quanto falta e o que dá para fazer. */
function Row({ item, run, onOpen, onFree }: RowProps) {
  const [cancelling, setCancelling] = useState(false);
  const [choosing, setChoosing] = useState(false);
  const [entering, setEntering] = useState(false);
  const steam = item.store === "steam";
  const failed = item.state === "failed";
  const set = (state: "paused" | "queued" | "cancelled") => run(api.setDownload(item.id, state));

  function enter() {
    setEntering(true);
    run(
      api
        .connectStore(item.store)
        .then((entered) => (entered ? api.setDownload(item.id, "queued") : undefined))
        .finally(() => setEntering(false)),
    );
  }

  return (
    <li className="border-t border-line py-3 first:border-t-0 first:pt-0">
      <div className="flex items-baseline justify-between gap-6">
        <span className="min-w-0 truncate font-medium">
          <TextButton onClick={() => onOpen(item.game)}>{item.title}</TextButton>{" "}
          <span className="text-sm font-normal text-soft">{STORE_NAME[item.store]}</span>
        </span>
        <span className="flex shrink-0 gap-5">
          {steam ? (
            <>
              <TextButton onClick={() => run(api.openSteamDownloads())}>{t("Ver na Steam")}</TextButton>
              {item.state === "queued" && <TextButton onClick={() => set("cancelled")}>{t("Tirar da fila")}</TextButton>}
            </>
          ) : (
            <>
              {item.state === "running" && <TextButton onClick={() => set("paused")}>{t("Pausar")}</TextButton>}
              {item.state === "paused" && <TextButton onClick={() => set("queued")}>{t("Continuar")}</TextButton>}
              {failed && item.fix === "login" && (
                <TextButton disabled={entering} onClick={enter}>
                  {entering ? t("Entrando") : FIX_LABEL.login}
                </TextButton>
              )}
              {/* Uma atualização tem que ficar onde o jogo já está. */}
              {failed && item.fix === "disk" && item.action === "install" && (
                <TextButton open={choosing} onClick={() => setChoosing(!choosing)}>
                  {FIX_LABEL.disk}
                </TextButton>
              )}
              {failed && item.fix === "disk" && item.action === "install" && (
                <TextButton onClick={onFree}>{t("Liberar espaço")}</TextButton>
              )}
              {failed && <TextButton onClick={() => set("queued")}>{t("Tentar de novo")}</TextButton>}
              {item.state === "queued" ? (
                <TextButton onClick={() => set("cancelled")}>{t("Tirar da fila")}</TextButton>
              ) : (
                <TextButton open={cancelling} onClick={() => setCancelling(!cancelling)}>
                  {failed ? t("Remover da lista") : t("Cancelar")}
                </TextButton>
              )}
            </>
          )}
        </span>
      </div>
      <p className="text-narrow text-sm text-soft">
        <span className={failed ? "text-danger" : "text-ink"}>{downloadLabel(item)}</span>
        {[waitingReason(item), downloadDetail(item)].filter(Boolean).map((text) => (
          <span key={text}>. {text}</span>
        ))}
      </p>
      {failed && (item.error || item.missingBytes) && (
        <p role="alert" className="pt-1 text-sm select-text">
          {item.missingBytes ? `${t("Faltam {falta} no disco", { falta: size(item.missingBytes) })}. ` : ""}
          {item.error}
        </p>
      )}
      {(item.state === "running" || item.state === "paused") && item.progress > 0 && (
        <progress value={item.progress} className="mt-2 h-1 w-full" />
      )}
      {choosing && (
        <Drives
          folder={item.folder}
          need={item.diskBytes ?? item.totalBytes}
          moving={!!item.doneBytes}
          onPick={(drive) => {
            setChoosing(false);
            run(api.moveDownload(item.id, drive));
          }}
        />
      )}
      {cancelling && (
        <div className="pt-2 text-sm">
          <CancelQuestion item={item} onKeep={() => setCancelling(false)} onCancel={() => set("cancelled")} />
        </div>
      )}
    </li>
  );
}

function Rules() {
  const load = useCallback(() => api.downloadRules(), []);
  const { data, error, reload } = useQuery(load);
  const { data: proxy } = useQuery(useCallback(() => api.systemProxy(), []));
  const [failure, setFailure] = useState<string>();
  if (!data) return error ? <ErrorText>{error}</ErrorText> : null;

  function save(rules: DownloadRules) {
    setFailure(undefined);
    api.saveDownloadRules(rules).then(reload, (e) => setFailure(String(e)));
  }
  const window = data.window;

  function saveSpeed(field: HTMLInputElement) {
    if (!data?.speedLimit) return;
    const shown = String(Number((data.speedLimit / 1024).toFixed(2)));
    if (field.value === shown) return;
    if (!field.value) {
      field.value = shown;
      return;
    }
    const speedLimit = Math.round(Math.max(Number(field.value), 0.2) * 1024);
    // Sem mudança no salvo, o campo não é recriado: volta a mostrar o valor.
    if (speedLimit === data.speedLimit) field.value = shown;
    else save({ ...data, speedLimit });
  }

  return (
    <Section title={t("Quando baixar")} hint={t("Vale para Epic, GOG e Amazon.")}>
      <label className="flex items-center gap-3 pb-2">
        <input
          type="checkbox"
          checked={data.pauseWhilePlaying}
          onChange={(e) => save({ ...data, pauseWhilePlaying: e.target.checked })}
        />
        {t("Parar enquanto um jogo estiver aberto")}
      </label>
      <label className="flex items-center gap-3 pb-2">
        <input
          type="checkbox"
          checked={window !== null}
          onChange={(e) => save({ ...data, window: e.target.checked ? [60, 420] : null })}
        />
        {t("Baixar só em um horário")}
      </label>
      {window && (
        <div className="flex gap-4 pb-2">
          <label>
            {t("Das")}{" "}
            <input
              type="time"
              value={clock(window[0])}
              onChange={(e) => e.target.value && save({ ...data, window: [minutes(e.target.value), window[1]] })}
              className="field"
            />
          </label>
          <label>
            {t("às")}{" "}
            <input
              type="time"
              value={clock(window[1])}
              onChange={(e) => e.target.value && save({ ...data, window: [window[0], minutes(e.target.value)] })}
              className="field"
            />
          </label>
        </div>
      )}
      <label className="flex items-center gap-3 pb-2">
        <input
          type="checkbox"
          checked={data.speedLimit !== null}
          onChange={(e) => save({ ...data, speedLimit: e.target.checked ? 5 * 1024 : null })}
        />
        {t("Limitar a velocidade")}
      </label>
      {data.speedLimit !== null && (
        <div className="pb-2">
          <label>
            <input
              key={data.speedLimit}
              type="number"
              min={0.2}
              step="any"
              aria-label={t("Limite em MB/s")}
              defaultValue={Number((data.speedLimit / 1024).toFixed(2))}
              onBlur={(e) => saveSpeed(e.target)}
              onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()}
              className="field w-24"
            />{" "}
            MB/s
          </label>
          {proxy && <p className="pt-1 text-sm text-soft">{t("Este PC já usa um proxy, então o limite não é aplicado.")}</p>}
        </div>
      )}
      {failure && <ErrorText>{failure}</ErrorText>}
    </Section>
  );
}

function Folders() {
  const { data, error, reload } = useQuery(useCallback(() => api.installDirs(), []));
  return (
    <Section title={t("Onde instalar")} hint={t("Vale para os próximos. Apague o campo para voltar ao padrão.")}>
      {error && <ErrorText>{error}</ErrorText>}
      {data?.map(([store, path]) => (
        <FolderField
          key={store}
          label={STORE_NAME[store]}
          value={path}
          onSave={(next) => api.setInstallDir(store, next).then(reload)}
        />
      ))}
    </Section>
  );
}

/** Os discos em uso: quanto os jogos ocupam e quanto ainda cabe. */
function Totals({ entries }: { entries: DiskEntry[] }) {
  const { data } = useQuery(useCallback(() => api.drives(), []));
  if (!data) return null;
  const root = (path: string) =>
    data
      .filter((drive) => path.toLowerCase().startsWith(drive.path.toLowerCase()))
      .sort((a, b) => b.path.length - a.path.length)[0]?.path;
  return (
    <ul className="pb-3">
      {data.map((drive) => {
        const own = entries.filter((entry) => root(entry.path) === drive.path);
        if (!own.length && data.length > 1) return null;
        const used = own.reduce((sum, entry) => sum + entry.sizeBytes, 0);
        return (
          <li key={drive.path}>
            {t("{disco}: {usado} em jogos, {livre} livres", {
              disco: driveName(drive.path).replace(/:$/, ""),
              usado: size(used),
              livre: size(drive.freeBytes),
            })}
          </li>
        );
      })}
    </ul>
  );
}

function DiskSection({ onOpen }: Props) {
  const { data, error, loading } = useQuery(useCallback(() => api.disk(), []));
  return (
    <Section title={t("Espaço em disco")} hint={t("Para arquivar ou desinstalar, abra o jogo e use Gerenciar.")}>
      {error && <ErrorText>{error}</ErrorText>}
      {loading && !data && <p className="text-soft">{t("Medindo as pastas")}</p>}
      {data && (
        <>
          <Totals entries={data} />
          <ul className="text-narrow text-sm">
            {data.map((entry) => (
              <li key={entry.copyId} className="flex items-baseline justify-between gap-6 border-t border-line py-1">
                <span className="min-w-0 truncate">
                  <TextButton onClick={() => onOpen(entry.game)}>{entry.title}</TextButton>
                  <span className="text-soft"> {STORE_NAME[entry.store]}</span>
                </span>
                <span className="shrink-0 text-soft">
                  {size(entry.sizeBytes)}, {usage(entry)}
                  {entry.idle && t(", bom para arquivar")}
                </span>
              </li>
            ))}
          </ul>
        </>
      )}
    </Section>
  );
}

function usage({ lastPlayed: played, installedAt }: DiskEntry): string {
  if (played) return t("jogado {lastPlayed}", { lastPlayed: lastPlayed(played) });
  return installedAt ? t("instalado {quando}, ainda não aberto", { quando: lastPlayed(installedAt) }) : t("ainda não aberto pela Arcádia");
}
