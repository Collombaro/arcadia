import { useCallback } from "react";
import { api, type Download } from "../lib/api";
import { size } from "../lib/format";
import { t } from "../lib/i18n";
import { driveName } from "../lib/useGameAction";
import { useQuery } from "../lib/useQuery";
import { ErrorText, TextButton } from "./Page";

interface DrivesProps {
  /** A pasta de agora: o disco dela não é uma opção. */
  folder: string;
  /** Quanto o jogo ocupa. `null` se não se sabe. */
  need: number | null;
  /** Já baixou uma parte, que será apagada. */
  moving: boolean;
  onPick: (drive: string) => void;
}

/** Os outros discos do PC, com o espaço livre de cada um. */
export function Drives({ folder, need, moving, onPick }: DrivesProps) {
  const { data, error } = useQuery(useCallback(() => api.drives(), []));
  if (!data) return error ? <ErrorText>{error}</ErrorText> : null;
  const current = data
    .filter((drive) => folder.toLowerCase().startsWith(drive.path.toLowerCase()))
    .sort((a, b) => b.path.length - a.path.length)[0];
  const others = data.filter((drive) => drive !== current);
  if (!others.length) {
    return <p className="py-2 text-sm">{t("Este PC não tem outro disco. Libere espaço e tente de novo.")}</p>;
  }
  return (
    <div className="max-w-md py-2 text-sm">
      <ul>
        {others.map((drive) => {
          const fits = need === null || drive.freeBytes >= need;
          return (
            <li key={drive.path} className="flex items-baseline justify-between gap-6 border-t border-line py-1">
              <span>
                {driveName(drive.path)}{" "}
                <span className="text-narrow text-soft">
                  {t("{livre} livres", { livre: size(drive.freeBytes) })}
                  {!fits && t(", também não cabe")}
                </span>
              </span>
              <TextButton disabled={!fits} onClick={() => onPick(drive.path)}>
                {t("Instalar aqui")}
              </TextButton>
            </li>
          );
        })}
      </ul>
      {moving && <p className="pt-1 text-soft">{t("O download recomeça do zero, e o que já baixou é apagado.")}</p>}
    </div>
  );
}

interface CancelProps {
  item: Download;
  onCancel: () => void;
  onKeep: () => void;
}

/** Cancelar apaga o que já baixou, e a pergunta diz quanto. */
export function CancelQuestion({ item, onCancel, onKeep }: CancelProps) {
  const lost = item.action === "install" && !!item.doneBytes;
  return (
    <span className="flex flex-wrap items-baseline gap-x-5 gap-y-1">
      <span>
        {lost
          ? t("O que já baixou ({tamanho}) será apagado.", { tamanho: size(item.doneBytes!) })
          : item.action === "install"
            ? t("O download sai da lista.")
            : t("O jogo fica como está agora.")}
      </span>
      <TextButton onClick={onCancel}>{lost ? t("Cancelar e apagar") : t("Sim, cancelar")}</TextButton>
      <TextButton onClick={onKeep}>{t("Deixar como está")}</TextButton>
    </span>
  );
}
