import { useState, type FormEvent } from "react";
import { ErrorText, Page, Section, TextButton } from "../components/Page";
import { api } from "../lib/api";
import { t } from "../lib/i18n";
import { useQuery } from "../lib/useQuery";

const FIELD = "block w-full border-b border-edge bg-panel px-3 py-2 outline-none focus:border-ink focus:bg-raised";

export function ReportPage() {
  const draft = useQuery(api.reportDraft);
  const [text, setText] = useState("");
  const [contact, setContact] = useState("");
  const [withLog, setWithLog] = useState(true);
  const [state, setState] = useState<"writing" | "sending" | "sent">("writing");
  const [error, setError] = useState<string>();

  async function send(e: FormEvent) {
    e.preventDefault();
    setState("sending");
    setError(undefined);
    try {
      await api.sendReport({
        text,
        contact: contact.trim(),
        details: draft.data?.details ?? "",
        log: withLog ? (draft.data?.log ?? "") : "",
      });
      setText("");
      setState("sent");
    } catch (e) {
      setError(String(e));
      setState("writing");
    }
  }

  if (state === "sent") {
    return (
      <Page title={t("Relatar um problema")}>
        <p role="status" className="mt-4 mb-3">
          {t("Relato enviado. Obrigado por ajudar a melhorar a Arcádia.")}
        </p>
        <TextButton onClick={() => setState("writing")}>{t("Escrever outro")}</TextButton>
      </Page>
    );
  }

  return (
    <Page title={t("Relatar um problema")}>
      <p className="mt-2 text-soft">{t("Conte o que deu errado. O relato vai direto para quem faz a Arcádia.")}</p>
      <form onSubmit={send}>
        <Section title={t("O que aconteceu")} hint={t("O que você fez, o que esperava e o que apareceu.")}>
          <textarea
            required
            autoFocus
            rows={7}
            maxLength={5000}
            aria-label={t("O que aconteceu")}
            value={text}
            onChange={(e) => setText(e.target.value)}
            className={`${FIELD} resize-y`}
          />
        </Section>
        <Section title={t("Seu e-mail")} hint={t("Opcional, só para receber a resposta.")}>
          <input
            type="email"
            maxLength={200}
            aria-label={t("Seu e-mail")}
            value={contact}
            onChange={(e) => setContact(e.target.value)}
            className={FIELD}
          />
        </Section>
        <Section title={t("O que vai junto")} hint={t("Nada além do que aparece nesta tela é enviado.")}>
          {draft.error && <ErrorText>{draft.error}</ErrorText>}
          <p className="text-narrow text-sm text-soft select-text">{draft.data?.details}</p>
          {draft.data?.log && (
            <>
              <label className="mt-3 flex items-baseline gap-2">
                <input type="checkbox" checked={withLog} onChange={(e) => setWithLog(e.target.checked)} />
                {t("Enviar os últimos erros registrados")}
              </label>
              {withLog && (
                <pre className="mt-2 max-h-40 overflow-y-auto bg-panel px-3 py-2 text-xs break-words whitespace-pre-wrap text-soft select-text">
                  {draft.data.log}
                </pre>
              )}
            </>
          )}
        </Section>
        <div className="mt-6">
          {error && <ErrorText>{error}</ErrorText>}
          <button
            type="submit"
            disabled={state === "sending" || draft.loading || !text.trim()}
            className="primary px-5 py-1.5"
          >
            {state === "sending" ? t("Enviando") : t("Enviar relato")}
          </button>
        </div>
      </form>
    </Page>
  );
}
