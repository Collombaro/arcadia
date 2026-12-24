import { useEffect, useState } from "react";
import { t } from "../lib/i18n";
import { tell, useNotice } from "../lib/notice";
import { TextButton } from "./Page";

/** Tempo para ler e desfazer. */
const STAYS = 12_000;

/** O que acabou de mudar na biblioteca, com o caminho de volta. */
export function NoticeBar() {
  const notice = useNotice();
  const [error, setError] = useState<string>();
  useEffect(() => {
    setError(undefined);
    if (!notice) return;
    const timer = setTimeout(() => tell(), STAYS);
    return () => clearTimeout(timer);
  }, [notice]);
  if (!notice) return null;
  return (
    <div role="status" className="flex flex-wrap items-baseline gap-x-5 border-t border-line bg-panel px-8 py-3">
      <span className={error ? "text-danger" : ""}>{error ?? notice.message}</span>
      {notice.undo && (
        <TextButton
          onClick={() =>
            void notice.undo!().then(
              () => tell(),
              (e) => setError(String(e)),
            )
          }
        >
          {t("Desfazer")}
        </TextButton>
      )}
      <span className="ml-auto">
        <TextButton onClick={() => tell()}>{t("Fechar")}</TextButton>
      </span>
    </div>
  );
}
