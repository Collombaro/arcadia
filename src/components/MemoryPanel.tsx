import { useCallback, useState, type FormEvent } from "react";
import { api, type Memory } from "../lib/api";
import { lastPlayed } from "../lib/format";
import { t } from "../lib/i18n";
import { useAction } from "../lib/useAction";
import { useQuery } from "../lib/useQuery";
import { ErrorText, TextButton } from "./Page";

/** Só a última: a biblioteca vem logo abaixo. */
const SHOWN = 1;

interface Props {
  group: number;
  /** A versão em que uma nota nova fica. */
  version: number;
  revision: number;
  /** O campo de uma nota nova está aberto? */
  writing: boolean;
  onWriting: (writing: boolean) => void;
}

/** O último print e as notas de onde a pessoa parou. */
export function MemoryPanel({ group, version, revision, writing, onWriting }: Props) {
  const load = useCallback(() => api.gameMemory(group), [group, revision]);
  const { data, reload } = useQuery(load);
  const { failure, run } = useAction(reload);
  const [all, setAll] = useState(false);
  const [editing, setEditing] = useState<number>();
  if (!data || (!data.shot && !data.notes.length && !data.skip && !writing)) return null;
  const notes = all ? data.notes : data.notes.slice(0, SHOWN);
  return (
    <section aria-label={t("Onde parei?")} className="flex flex-wrap gap-x-6 gap-y-3 px-gutter pt-6">
      {data.shot && (
        <figure className="w-64">
          <img src={data.shot} alt={t("Última tela")} className="w-full" />
          <figcaption className="pt-1 text-sm">
            <TextButton onClick={() => run(api.deleteShot(group))}>{t("Apagar este print")}</TextButton>
          </figcaption>
        </figure>
      )}
      <div className="min-w-64 flex-1">
        <h2 className="font-semibold">{t("Onde parei?")}</h2>
        {failure && <ErrorText>{failure}</ErrorText>}
        <ul className="max-w-2xl">
          {notes.map((note) => (
            <li key={note.id} className="border-t border-line py-2 first:border-t-0">
              {editing === note.id ? (
                <NoteForm
                  start={note.note}
                  onCancel={() => setEditing(undefined)}
                  onSave={(text) => run(api.editNote(note.id, text), () => setEditing(undefined))}
                />
              ) : (
                <NoteLine
                  note={note}
                  onEdit={() => setEditing(note.id)}
                  onDelete={() => run(api.editNote(note.id, ""))}
                />
              )}
            </li>
          ))}
        </ul>
        {writing && (
          <NoteForm
            start=""
            onCancel={() => onWriting(false)}
            onSave={(text) => run(api.addNote(version, text), () => onWriting(false))}
          />
        )}
        <div className="flex flex-wrap gap-x-5 pt-1 text-sm">
          {!writing && <TextButton onClick={() => onWriting(true)}>{t("Escrever uma nota")}</TextButton>}
          {data.notes.length > SHOWN && (
            <TextButton onClick={() => setAll(!all)}>
              {all ? t("Mostrar menos") : t("Ver todas as notas ({length})", { length: data.notes.length })}
            </TextButton>
          )}
          {data.skip && (
            <TextButton onClick={() => run(api.skipNotes(group, false))}>{t("Voltar a perguntar ao fechar")}</TextButton>
          )}
        </div>
      </div>
    </section>
  );
}

function NoteLine(props: { note: Memory["notes"][number]; onEdit: () => void; onDelete: () => void }) {
  const { note } = props;
  return (
    <>
      <p className="select-text">{note.note}</p>
      <p className="text-narrow flex items-baseline gap-4 text-sm text-soft">
        {lastPlayed(note.at)}
        <TextButton onClick={props.onEdit}>{t("Editar")}</TextButton>
        <TextButton onClick={props.onDelete}>{t("Apagar")}</TextButton>
      </p>
    </>
  );
}

function NoteForm(props: { start: string; onSave: (text: string) => void; onCancel: () => void }) {
  const [text, setText] = useState(props.start);
  function submit(e: FormEvent) {
    e.preventDefault();
    if (text.trim()) props.onSave(text);
  }
  return (
    <form onSubmit={submit} className="flex max-w-2xl flex-wrap items-baseline gap-x-5 gap-y-1 py-1">
      <input
        autoFocus
        value={text}
        maxLength={280}
        aria-label={t("Nota")}
        placeholder={t("Ex.: antes do chefe do pântano")}
        onChange={(e) => setText(e.target.value)}
        onKeyDown={(e) => e.key === "Escape" && props.onCancel()}
        className="field min-w-48 flex-1"
      />
      <button type="submit" disabled={!text.trim()} className="primary px-4 py-0.5">
        {t("Guardar")}
      </button>
      <TextButton onClick={props.onCancel}>{t("Cancelar")}</TextButton>
    </form>
  );
}
