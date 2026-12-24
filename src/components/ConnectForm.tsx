import { useState, type FormEvent, type InputHTMLAttributes, type ReactNode } from "react";
import { ErrorText, TextButton } from "./Page";
import { t } from "../lib/i18n";

interface Props {
  ready: boolean;
  onSubmit: () => Promise<void>;
  onClose: () => void;
  children: ReactNode;
}

/** Formulário de conexão de uma loja. Fecha quando a conexão dá certo. */
export function ConnectForm({ ready, onSubmit, onClose, children }: Props) {
  const [error, setError] = useState<string>();
  const [sending, setSending] = useState(false);

  function submit(event: FormEvent) {
    event.preventDefault();
    setSending(true);
    setError(undefined);
    onSubmit().then(onClose, (e) => {
      setError(String(e));
      setSending(false);
    });
  }

  return (
    <form onSubmit={submit} className="mt-3 bg-panel px-4 py-4">
      {children}
      {error && (
        <div className="pt-3">
          <ErrorText>{error}</ErrorText>
        </div>
      )}
      <div className="mt-4 flex items-baseline gap-5">
        <button
          type="submit"
          disabled={sending || !ready}
          className="primary px-5 py-1.5"
        >
          {sending ? t("Conferindo") : t("Conectar")}
        </button>
        <TextButton onClick={onClose} disabled={sending}>
          {t("Cancelar")}
        </TextButton>
      </div>
    </form>
  );
}

/** Abre uma página no navegador da pessoa. */
export function OpenLink({ open, children }: { open: () => Promise<void>; children: ReactNode }) {
  const [error, setError] = useState<string>();
  return (
    <>
      <TextButton onClick={() => void open().catch((e) => setError(String(e)))}>{children}</TextButton>
      {error && <ErrorText>{error}</ErrorText>}
    </>
  );
}

export function Field({
  label,
  hint,
  ...input
}: { label: string; hint: string } & InputHTMLAttributes<HTMLInputElement>) {
  return (
    <label className="mt-4 block">
      <span className="block font-medium">{label}</span>
      <input
        {...input}
        spellCheck={false}
        autoComplete="off"
        className="field mt-1 w-full"
      />
      <span className="mt-1 block text-sm text-soft">{hint}</span>
    </label>
  );
}
