import { useEffect, useState } from "react";
import { api, onSessionEnded, type SessionEnded } from "../lib/api";
import { t } from "../lib/i18n";
import { TextButton } from "./Page";

/**
 * Pergunta onde a pessoa parou quando um jogo fecha. Fica no rodapé e não puxa o
 * foco: ela pode estar escrevendo em outro campo.
 */
export function NotePrompt() {
  const [session, setSession] = useState<SessionEnded>();
  const [note, setNote] = useState("");
  const [error, setError] = useState<string>();
  useEffect(
    () =>
      onSessionEnded((ended) => {
        setSession(ended);
        setNote("");
        setError(undefined);
      }),
    [],
  );
  if (!session) return null;

  function finish(action: Promise<unknown>) {
    action.then(
      () => setSession(undefined),
      (e) => setError(String(e)),
    );
  }

  return (
    <form
      className="flex flex-wrap items-baseline gap-x-5 gap-y-2 border-t border-line bg-panel px-8 py-3"
      onSubmit={(e) => {
        e.preventDefault();
        if (note.trim()) finish(api.addNote(session.versionId, note));
      }}
    >
      <label className="flex min-w-72 flex-1 flex-wrap items-baseline gap-x-4 gap-y-1 font-semibold">
        {t("Onde você parou em {title}?", { title: session.title })}
        <input
          value={note}
          maxLength={280}
          onChange={(e) => setNote(e.target.value)}
          placeholder={t("Ex.: antes do chefe do pântano")}
          className="field min-w-48 flex-1 font-normal"
        />
      </label>
      <button type="submit" disabled={!note.trim()} className="primary px-5 py-1">
        {t("Guardar")}
      </button>
      <TextButton onClick={() => setSession(undefined)}>{t("Agora não")}</TextButton>
      <TextButton onClick={() => finish(api.skipNotes(session.groupId, true))}>
        {t("Não perguntar para este jogo")}
      </TextButton>
      {error && <p className="w-full text-danger">{error}</p>}
    </form>
  );
}
