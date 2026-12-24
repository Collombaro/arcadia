import { useState, type FormEvent } from "react";
import { api } from "../lib/api";
import { ErrorText, Section, TextButton } from "./Page";
import { t } from "../lib/i18n";

/** Jogos que nenhuma loja conectada lista: outras lojas e programas soltos. */
export function ManualSection({ games }: { games: number }) {
  const [title, setTitle] = useState("");
  const [program, setProgram] = useState("");
  const [error, setError] = useState<string>();
  const [added, setAdded] = useState<string>();

  async function pick() {
    setError(undefined);
    try {
      const path = await api.pickProgram();
      if (!path) return;
      setProgram(path);
      // A pasta do jogo costuma ter o nome dele.
      const folder = path.split(/[\\/]/).slice(-2, -1)[0];
      setTitle((current) => current || folder || "");
    } catch (e) {
      setError(String(e));
    }
  }

  function submit(event: FormEvent) {
    event.preventDefault();
    setError(undefined);
    setAdded(undefined);
    api.addManualGame(title, program).then(
      () => {
        setAdded(title.trim());
        setTitle("");
        setProgram("");
      },
      (e) => setError(String(e)),
    );
  }

  return (
    <Section
      title={t("Jogos avulsos")}
      hint={t("Jogos da EA, Ubisoft, Battle.net ou de qualquer outro lugar. Eles ganham a aba Avulsos.")}
    >
      {games > 0 && (
        <p className="pb-2 text-soft">
          {t("{games} {valor}. Para corrigir ou tirar um, abra o jogo e use Gerenciar.", { games, valor: games === 1 ? t("jogo adicionado") : t("jogos adicionados") })}
        </p>
      )}
      <form onSubmit={submit} className="text-sm">
        <div className="flex items-baseline gap-4 pb-2">
          <input
            value={program}
            onChange={(e) => setProgram(e.target.value)}
            placeholder={t("Programa que abre o jogo")}
            aria-label={t("Programa que abre o jogo")}
            className="field flex-1"
          />
          <TextButton onClick={() => void pick()}>{t("Escolher")}</TextButton>
        </div>
        <div className="flex items-baseline gap-4">
          <input
            value={title}
            onChange={(e) => setTitle(e.target.value)}
            placeholder={t("Nome do jogo")}
            aria-label={t("Nome do jogo")}
            className="field flex-1"
          />
          <button type="submit" disabled={!title.trim() || !program.trim()} className="primary px-4 py-1">
            {t("Adicionar")}
          </button>
        </div>
      </form>
      {error && <ErrorText>{error}</ErrorText>}
      {added && (
        <p role="status" className="pt-2 text-soft">
          {t("{added} entrou na biblioteca.", { added })}
        </p>
      )}
    </Section>
  );
}
