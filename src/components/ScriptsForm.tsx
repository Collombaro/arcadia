import { useEffect, useState, type FormEvent } from "react";
import { api, type Scripts } from "../lib/api";
import { Button } from "./ManageWindow";
import { ErrorText } from "./Page";
import { t } from "../lib/i18n";

const FIELDS: [keyof Scripts, string][] = [
  ["before", t("Antes de abrir")],
  ["after", t("Depois de fechar")],
];

/** Comandos que rodam antes e depois do jogo. */
export function ScriptsForm({ group }: { group: number }) {
  const [scripts, setScripts] = useState<Scripts>();
  const [status, setStatus] = useState<string>();
  const [error, setError] = useState<string>();

  useEffect(() => {
    let current = true;
    api.scripts(group).then(
      (value) => current && setScripts(value),
      (e) => current && setError(String(e)),
    );
    return () => {
      current = false;
    };
  }, [group]);

  function submit(event: FormEvent) {
    event.preventDefault();
    setStatus(undefined);
    setError(undefined);
    api.saveScripts(group, scripts!).then(
      () => setStatus(t("Comandos guardados.")),
      (e) => setError(String(e)),
    );
  }

  return (
    <>
      <p className="pb-3 text-soft">{t("Comandos antes e depois do jogo")}</p>
      {error && <ErrorText>{error}</ErrorText>}
      {scripts && (
        <form onSubmit={submit} className="max-w-2xl pt-2">
          {FIELDS.map(([name, label]) => (
            <label key={name} className="flex items-baseline gap-4 pb-2">
              <span className="w-32 shrink-0">{label}</span>
              <input
                value={scripts[name] ?? ""}
                onChange={(e) => setScripts({ ...scripts, [name]: e.target.value })}
                spellCheck={false}
                placeholder={name === "before" ? '"C:\\Ferramentas\\perfil.bat"' : ""}
                className="min-w-0 flex-1 border-b border-edge bg-ground px-2.5 py-1.5 font-mono outline-none placeholder:text-soft focus:border-ink"
              />
            </label>
          ))}
          <p className="pb-2 text-soft">
            {t("Rodam na pasta do jogo, com o seu usuário. O jogo espera o primeiro por até 1 minuto. Só escreva comandos que você conhece.")}
          </p>
          <Button submit>{t("Guardar comandos")}</Button>
          <span role="status" className="pl-4 text-soft">
            {status}
          </span>
        </form>
      )}
    </>
  );
}
