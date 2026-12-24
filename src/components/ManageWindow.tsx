import { useCallback, useState, type FormEvent, type ReactNode } from "react";
import { api, type Dlc, type Game, type LaunchCopy, type Store } from "../lib/api";
import { size } from "../lib/format";
import { t } from "../lib/i18n";
import { tell } from "../lib/notice";
import { STORE_NAME } from "../lib/stores";
import { useQuery } from "../lib/useQuery";
import { Backups } from "./Backups";
import { CompareTable } from "./CompareTable";
import { Drives } from "./Drives";
import { Toggle } from "./FilterBar";
import { JoinForm } from "./JoinForm";
import { Modal } from "./Modal";
import { TextButton } from "./Page";
import { ScriptsForm } from "./ScriptsForm";

const SECTIONS = {
  install: t("Instalação"),
  saves: t("Saves"),
  extras: t("Conteúdo adicional"),
  versions: t("Versões"),
  scripts: t("Comandos"),
};
export type Section = keyof typeof SECTIONS;

interface Props {
  game: Game;
  /** Na aba de uma loja, só a cópia dela. */
  store: Store | null;
  copies: LaunchCopy[];
  dlcs: Dlc[];
  /** A seção que já abre na frente. */
  start?: Section;
  onJoin: (other: Game) => Promise<unknown>;
  /** Algo mudou nas cópias sem a biblioteca avisar. */
  onChanged: () => void;
  onClose: () => void;
}

/** Roda uma ação e guarda a resposta para o lugar de onde ela saiu, ou para `then`. */
export type Run = (
  place: string,
  action: () => Promise<unknown>,
  done?: string | ((result: unknown) => string),
  then?: string,
) => void;

/** O alto da seção: para quando a ação muda os botões que estavam embaixo. */
const TOP = "top";

interface Answer {
  place: string;
  text: string;
  failed?: boolean;
}

/** Tudo o que se faz com o jogo além de jogar, numa janela dividida em seções. */
export function ManageWindow({ game, store, copies, dlcs, start = "install", onJoin, onChanged, onClose }: Props) {
  const [section, setSection] = useState<Section>(start);
  const [chosen, setChosen] = useState<number>();
  const [answer, setAnswer] = useState<Answer>();
  const [busy, setBusy] = useState<string>();
  /** Ação esperando confirmação. */
  const [confirm, setConfirm] = useState<string>();
  /** Último save levado, à espera de saber se funcionou. */
  const [tested, setTested] = useState<[number, number]>();
  const copy = copies.find((c) => c.copyId === chosen) ?? copies.find((c) => c.installed) ?? copies[0];
  /** Duas edições na mesma loja precisam do nome para não se confundir. */
  const label = (c: LaunchCopy) =>
    copies.filter((other) => other.store === c.store).length > 1
      ? `${STORE_NAME[c.store]}: ${c.version}`
      : STORE_NAME[c.store];
  const measured = useQuery(
    useCallback(() => (copy?.installed ? api.disk() : Promise.resolve([])), [copy?.copyId, copy?.installed]),
  );
  const bytes = measured.data?.find((entry) => entry.copyId === copy?.copyId)?.sizeBytes;

  function clear() {
    setAnswer(undefined);
    setConfirm(undefined);
  }

  const run: Run = (place, action, done, then = place) => {
    clear();
    setBusy(place);
    action()
      .then(
        (result) => {
          const text = typeof done === "function" ? done(result) : (done ?? (typeof result === "string" ? result : ""));
          if (text) setAnswer({ place: then, text });
          onChanged();
        },
        (e) => setAnswer({ place, text: String(e), failed: true }),
      )
      .finally(() => setBusy(undefined));
  };

  /** A resposta de uma ação, ao lado do botão dela. */
  const reply = (place: string) =>
    busy === place ? (
      <p role="status" className="pt-1 text-sm">
        {t("Trabalhando")}
      </p>
    ) : (
      answer?.place === place && (
        <p role={answer.failed ? "alert" : "status"} className={`pt-1 text-sm select-text ${answer.failed ? "text-danger" : ""}`}>
          {answer.text}
        </p>
      )
    );

  const simple = (
    name: string,
    detail: string,
    action: () => Promise<unknown>,
    done?: string | ((result: unknown) => string),
  ) => (
    <Action key={name} name={name} detail={detail} answer={reply(name)}>
      <Button disabled={!!busy} onClick={() => run(name, action, done)}>
        {name}
      </Button>
    </Action>
  );

  /** Uma ação que pede um segundo clique antes de acontecer. */
  const risky = (
    name: string,
    detail: string,
    action: () => Promise<unknown>,
    options: {
      done?: string | ((result: unknown) => string);
      /** O que acontece se confirmar. */
      warning?: string;
      yes: string;
      destroys?: boolean;
      then?: string;
    },
  ) => (
    <Action key={name} name={name} detail={detail} answer={reply(name)}>
      {confirm === name ? (
        <span className="flex max-w-80 flex-wrap items-center justify-end gap-1.5">
          {options.warning && <span className="w-full text-right text-sm">{options.warning}</span>}
          <Button onClick={() => setConfirm(undefined)}>{t("Não")}</Button>
          <Button danger={options.destroys} onClick={() => run(name, action, options.done, options.then)}>
            {options.yes}
          </Button>
        </span>
      ) : (
        <Button disabled={!!busy} onClick={() => setConfirm(name)}>
          {name}
        </Button>
      )}
    </Action>
  );

  /** "20XX desinstalado, 1 GB liberado." */
  const freed = (sentence: (freed: string) => string, plain: string) => (result: unknown) =>
    typeof result === "number" && result > 0 ? sentence(size(result)) : plain;

  function install(c: LaunchCopy) {
    const title = game.title;
    if (c.store === "manual") {
      return (
        <>
          <Rename key={c.copyId} copy={c} title={title} busy={!!busy} run={run} answer={reply("rename")} />
          <Action name={t("Programa que abre o jogo")} detail={c.path ?? t("Não encontrado")} answer={reply("program")}>
            <Button
              disabled={!!busy}
              onClick={() =>
                run("program", async () => {
                  const path = await api.pickProgram();
                  if (!path) return "";
                  await api.replaceProgram(c.copyId, path);
                  return t("Trocado para {path}", { path });
                })
              }
            >
              {t("Escolher outro")}
            </Button>
          </Action>
          {risky(
            t("Tirar da biblioteca"),
            t("Os arquivos ficam no PC."),
            async () => {
              await api.removeManualGame(c.copyId);
              tell({ message: t("{title} saiu da biblioteca.", { title }) });
              onClose();
            },
            { yes: t("Tirar") },
          )}
        </>
      );
    }
    if (c.store === "itch") {
      return (
        <p className="py-4 text-soft">
          {c.installed ? t("Atualizar e desinstalar é pelo app da itch.io.") : t("Instala pelo app da itch.io.")}
        </p>
      );
    }
    if (!c.installed) {
      return (
        <>
          {simple(
            t("Instalar"),
            c.store === "steam" ? t("A Steam abre e pergunta onde guardar.") : t("Baixa o jogo para este PC."),
            () => api.enqueue(c.copyId, "install"),
            c.store === "steam" ? t("Confirme na janela da Steam.") : t("{title} entrou na fila de downloads.", { title }),
          )}
          {c.store !== "steam" && (
            <>
              <OtherDrive copy={c} busy={!!busy} run={run} answer={reply("drive")} title={title} />
              <Folder busy={!!busy} run={run} answer={reply("folder")} copy={c} />
            </>
          )}
        </>
      );
    }
    const place = c.path ?? "";
    return (
      <>
        <p className="pb-3 text-sm text-soft select-text">
          {bytes && place ? t("{tamanho} em {pasta}", { tamanho: size(bytes), pasta: place }) : place}
        </p>
        {c.store !== "steam" &&
          simple(
            t("Atualizar"),
            t("Baixa a versão mais nova, se houver."),
            () => api.enqueue(c.copyId, "update"),
            t("Na fila. O resultado aparece em Downloads."),
          )}
        {simple(
          t("Verificar arquivos"),
          t("Confere o jogo e baixa de novo só o que estiver com defeito."),
          () => api.enqueue(c.copyId, "verify"),
          c.store === "steam" ? t("A Steam está conferindo.") : t("Na fila. O resultado aparece em Downloads."),
        )}
        {risky(
          t("Arquivar"),
          t("Guarda os saves e as configurações e desinstala."),
          () => api.archive(c.copyId),
          {
            yes: t("Guardar e desinstalar"),
            warning: t("Os saves voltam com um clique quando você instalar de novo."),
            then: TOP,
            done: freed(
              (liberado) => t("{title} arquivado, {liberado} liberados. Os saves estão guardados.", { title, liberado }),
              c.store === "steam" ? t("Saves guardados. Confirme a desinstalação na Steam.") : t("{title} arquivado. Os saves estão guardados.", { title }),
            ),
          },
        )}
        {risky(t("Desinstalar"), t("Apaga o jogo deste PC."), () => api.uninstall(c.copyId), {
          yes: bytes ? t("Apagar {tamanho}", { tamanho: size(bytes) }) : t("Desinstalar"),
          destroys: true,
          then: TOP,
          warning: t("Os saves que ficam fora da pasta do jogo continuam no PC. Para guardar todos, use Arquivar."),
          done: freed(
            (liberado) => t("{title} desinstalado, {liberado} liberados.", { title, liberado }),
            c.store === "steam" ? t("Confirme a desinstalação na janela da Steam.") : t("{title} desinstalado.", { title }),
          ),
        })}
      </>
    );
  }

  function saves(c: LaunchCopy) {
    if (!c.installed) return <p className="py-4 text-soft">{t("Instale o jogo para cuidar dos saves dele.")}</p>;
    return (
      <>
        <Backups key={c.copyId} copy={c.copyId} run={run} busy={!!busy} reply={reply} />
        {copies
          .filter((other) => other.installed && other.copyId !== c.copyId)
          .map((other) =>
            risky(
              t("Levar save para {nome}", { nome: label(other) }),
              t("O save de destino é guardado antes."),
              () =>
                api.bridge(c.copyId, other.copyId).then((result) => {
                  setTested([c.copyId, other.copyId]);
                  return result;
                }),
              { yes: t("Levar") },
            ),
          )}
        {tested && (
          <Action name={t("Depois de abrir o jogo: o save funcionou?")}>
            <span className="flex gap-1.5">
              {[true, false].map((works) => (
                <Button
                  key={String(works)}
                  onClick={() => {
                    setTested(undefined);
                    run("tests", () => api.markBridge(tested[0], tested[1], works), t("Anotado."));
                  }}
                >
                  {works ? t("Funcionou") : t("Não funcionou")}
                </Button>
              ))}
            </span>
          </Action>
        )}
        {reply("tests")}
        <BridgeTests title={game.title} changed={tested} />
      </>
    );
  }

  return (
    <Modal label={t("Gerenciar")} onClose={onClose}>
      <div className="flex h-[min(38rem,calc(100vh-6rem))]">
        <nav aria-label={t("Gerenciar")} className="flex w-52 shrink-0 flex-col bg-ground py-6">
          <h2 className="title-wide line-clamp-3 px-5 pb-5 text-lg leading-tight">{game.title}</h2>
          {(Object.keys(SECTIONS) as Section[])
            // Nenhuma loja informa o conteúdo de um jogo adicionado à mão.
            .filter((id) => id !== "extras" || dlcs.length > 0 || copies.some((c) => c.store !== "manual"))
            .map((id) => (
              <button
                key={id}
                type="button"
                aria-current={section === id ? "page" : undefined}
                onClick={() => {
                  clear();
                  setSection(id);
                }}
                className="border-l-2 border-transparent px-5 py-2 text-left text-soft -outline-offset-2 hover:text-ink aria-[current]:border-accent aria-[current]:bg-panel aria-[current]:text-ink"
              >
                {SECTIONS[id]}
              </button>
            ))}
        </nav>
        <div className="flex min-w-0 flex-1 flex-col">
          <div className="flex items-baseline justify-between gap-6 px-7 pt-6 pb-3">
            <h3 className="title-wide text-2xl">{SECTIONS[section]}</h3>
            <TextButton onClick={onClose}>{t("Fechar")}</TextButton>
          </div>
          <div className="min-h-0 flex-1 overflow-y-auto px-7 pb-6">
            {(section === "install" || section === "saves") && (
              <>
                {copies.length > 1 && (
                  <div className="flex flex-wrap gap-1.5 pb-3">
                    {copies.map((c) => (
                      <Toggle
                        key={c.copyId}
                        on={c === copy}
                        onChange={() => {
                          clear();
                          setChosen(c.copyId);
                        }}
                      >
                        {label(c)}
                      </Toggle>
                    ))}
                  </div>
                )}
                {answer?.place === TOP && <div className="pb-3">{reply(TOP)}</div>}
                {copy && (section === "install" ? install(copy) : saves(copy))}
              </>
            )}
            {section === "extras" && <Extras dlcs={dlcs} copies={copies} busy={!!busy} run={run} reply={reply} />}
            {section === "versions" && (
              <>
                {copies.length > 1 && !store && <CompareTable group={game.id} />}
                <JoinForm game={game} onPick={(other) => run("join", () => onJoin(other))} />
                {reply("join")}
              </>
            )}
            {section === "scripts" && <ScriptsForm group={game.id} />}
          </div>
        </div>
      </div>
    </Modal>
  );
}

interface ActionProps {
  name: string;
  detail?: string;
  /** O que a ação respondeu. */
  answer?: ReactNode;
  children: ReactNode;
}

/** Uma ação com a explicação ao lado, para ninguém clicar sem saber. */
export function Action({ name, detail, answer, children }: ActionProps) {
  return (
    <div className="border-t border-line py-3.5">
      <div className="flex items-center justify-between gap-6">
        <div className="min-w-0">
          <div className="font-medium">{name}</div>
          {detail && <div className="text-sm break-words text-soft">{detail}</div>}
        </div>
        <div className="shrink-0">{children}</div>
      </div>
      {answer}
    </div>
  );
}

interface ButtonProps {
  onClick?: () => void;
  disabled?: boolean;
  submit?: boolean;
  /** Apaga algo de vez. */
  danger?: boolean;
  children: ReactNode;
}

export function Button(props: ButtonProps) {
  return (
    <button
      type={props.submit ? "submit" : "button"}
      onClick={props.onClick}
      disabled={props.disabled}
      className={`control hover:brightness-125 disabled:opacity-50 ${props.danger ? "font-semibold text-danger hover:text-danger" : "text-ink"}`}
    >
      {props.children}
    </button>
  );
}

interface ExtrasProps {
  dlcs: Dlc[];
  copies: LaunchCopy[];
  busy: boolean;
  run: Run;
  reply: (place: string) => ReactNode;
}

/** As DLCs que a pessoa tem, por loja. */
function Extras({ dlcs, copies, busy, run, reply }: ExtrasProps) {
  const stores = [...new Set(dlcs.map((dlc) => dlc.store))];
  if (!stores.length) {
    const known = copies.some((copy) => ["steam", "gog", "epic"].includes(copy.store));
    return (
      <p className="py-4 text-soft">
        {known
          ? t("Você não tem conteúdo adicional deste jogo, ou a loja ainda não foi sincronizada.")
          : t("Esta loja não informa o conteúdo adicional.")}
      </p>
    );
  }
  return (
    <>
      {reply("split")}
      {stores.map((store) => {
        const own = dlcs.filter((dlc) => dlc.store === store);
        return (
          <section key={store} aria-label={STORE_NAME[store]} className="pb-6">
            <h4 className="pb-2 font-semibold">
              {STORE_NAME[store]} <span className="text-narrow font-normal text-soft">{own.length}</span>
            </h4>
            <ul>
              {own.map((dlc) => (
                <li key={dlc.title} className="flex items-center justify-between gap-6 border-t border-line py-2">
                  <span className="select-text">{dlc.title}</span>
                  {dlc.version !== null && (
                    <Button
                      disabled={busy}
                      onClick={() =>
                        run("split", () => api.splitVersion(dlc.version!), t("{title} agora é um jogo à parte.", { title: dlc.title }))
                      }
                    >
                      {t("É um jogo à parte")}
                    </Button>
                  )}
                </li>
              ))}
            </ul>
          </section>
        );
      })}
    </>
  );
}

interface CopyAction {
  copy: LaunchCopy;
  busy: boolean;
  run: Run;
  answer: ReactNode;
}

/** Corrige o nome de um jogo adicionado à mão. */
function Rename({ copy, title, busy, run, answer }: CopyAction & { title: string }) {
  const [text, setText] = useState(title);
  function submit(e: FormEvent) {
    e.preventDefault();
    if (text.trim() && text.trim() !== title) {
      run("rename", () => api.renameManualGame(copy.copyId, text.trim()), t("Nome guardado."));
    }
  }
  return (
    <form onSubmit={submit} className="border-t border-line py-3.5">
      <label className="block">
        <span className="block font-medium">{t("Nome do jogo")}</span>
        <span className="flex items-center gap-3 pt-1">
          <input value={text} onChange={(e) => setText(e.target.value)} spellCheck={false} className="field flex-1" />
          <Button submit disabled={busy || !text.trim() || text.trim() === title}>
            {t("Guardar")}
          </Button>
        </span>
      </label>
      {answer}
    </form>
  );
}

/** Instala fora da pasta de sempre. */
function OtherDrive({ copy, title, busy, run, answer }: CopyAction & { title: string }) {
  const [open, setOpen] = useState(false);
  const { data } = useQuery(useCallback(() => api.room(copy.copyId), [copy.copyId]));
  if (!data) return null;
  return (
    <Action name={t("Instalar em outro disco")} detail={t("Sem isto, vai para {folder}", { folder: data.folder })} answer={answer}>
      {open ? (
        <Drives
          folder={data.folder}
          need={data.diskBytes}
          moving={false}
          onPick={(drive) => {
            setOpen(false);
            run("drive", () => api.enqueue(copy.copyId, "install", drive), t("{title} entrou na fila de downloads.", { title }));
          }}
        />
      ) : (
        <Button disabled={busy} onClick={() => setOpen(true)}>
          {t("Ver os discos")}
        </Button>
      )}
    </Action>
  );
}

/** Adota um jogo que já está no PC. */
function Folder({ copy, busy, run, answer }: CopyAction) {
  return (
    <Action
      name={t("Já está no PC")}
      detail={t("Escolha a pasta, e a Arcádia usa o que já está lá em vez de baixar de novo.")}
      answer={answer}
    >
      <Button
        disabled={busy}
        onClick={() =>
          run("folder", async () => {
            const path = await api.pickFolder(null);
            return path ? api.importFolder(copy.copyId, path) : "";
          })
        }
      >
        {t("Escolher a pasta")}
      </Button>
    </Action>
  );
}

/** O que a pessoa já anotou sobre levar o save deste jogo entre lojas. */
function BridgeTests({ title, changed }: { title: string; changed: unknown }) {
  const { data } = useQuery(useCallback(() => api.bridgeTests(), [changed]));
  const own = data?.filter((test) => test.title === title) ?? [];
  if (!own.length) return null;
  return (
    <ul className="border-t border-line pt-3 text-sm text-soft">
      {own.map((test) => (
        <li key={`${test.from}-${test.to}`}>
          {test.works
            ? t("O save da {de} funcionou na {para}.", { de: STORE_NAME[test.from], para: STORE_NAME[test.to] })
            : t("O save da {de} não funcionou na {para}.", { de: STORE_NAME[test.from], para: STORE_NAME[test.to] })}
        </li>
      ))}
    </ul>
  );
}
