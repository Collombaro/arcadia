import { useEffect, useState } from "react";
import { api } from "../lib/api";
import { t } from "../lib/i18n";
import { ErrorText, TextButton } from "./Page";

interface Props {
  label: string;
  value: string;
  placeholder?: string;
  onSave: (path: string) => Promise<unknown>;
}

/** Uma pasta, escolhida na janela do sistema ou escrita. Guarda ao sair do campo. */
export function FolderField({ label, value, placeholder, onSave }: Props) {
  const [text, setText] = useState(value);
  const [status, setStatus] = useState<"saving" | "saved">();
  const [error, setError] = useState<string>();
  useEffect(() => setText(value), [value]);

  function save(path: string) {
    if (path === value) return;
    setError(undefined);
    setStatus("saving");
    onSave(path).then(
      () => setStatus("saved"),
      (e) => {
        setStatus(undefined);
        setError(String(e));
      },
    );
  }

  async function pick() {
    try {
      const path = await api.pickFolder(text || null);
      if (!path) return;
      setText(path);
      save(path);
    } catch (e) {
      setError(String(e));
    }
  }

  return (
    <div className="pb-3">
      <label className="flex items-baseline gap-4">
        <span className="w-20 shrink-0">{label}</span>
        <input
          value={text}
          onChange={(e) => {
            setText(e.target.value);
            setStatus(undefined);
          }}
          onBlur={() => save(text.trim())}
          onKeyDown={(e) => e.key === "Enter" && save(text.trim())}
          placeholder={placeholder}
          spellCheck={false}
          className="field flex-1"
        />
        <TextButton onClick={() => void pick()}>{t("Escolher")}</TextButton>
        <span role="status" className="w-20 text-sm text-soft">
          {status === "saving" ? t("Guardando") : status === "saved" ? t("Guardado") : ""}
        </span>
      </label>
      {error && <ErrorText>{error}</ErrorText>}
    </div>
  );
}
