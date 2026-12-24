import { useState } from "react";
import { resized, type ArtSize } from "../lib/art";

interface Props {
  url: string | null;
  /** Arte larga para o lugar de uma capa em pé que falta. Aparece inteira. */
  wide?: string | null;
  size: ArtSize;
  title: string;
  className: string;
  /** Carrega já, na frente das outras. */
  first?: boolean;
}

/** Arte do jogo. Sem nenhuma imagem, mostra o título em corpo grande. */
export function Art({ url, wide, size, title, className, first }: Props) {
  const [failed, setFailed] = useState<string[]>([]);
  // Se a versão reduzida não existir, tenta a original.
  const own = url ? [resized(url, size), url] : [];
  const fallback = wide ? [resized(wide, "banner"), wide] : [];
  const src = [...own, ...fallback].find((u) => !failed.includes(u));
  if (src) {
    return (
      <img
        src={src}
        alt=""
        loading={first ? "eager" : "lazy"}
        fetchPriority={first ? "high" : undefined}
        decoding="async"
        draggable={false}
        onError={() => setFailed((list) => [...list, src])}
        className={`bg-raised ${own.includes(src) ? "object-cover" : "object-contain"} ${className}`}
      />
    );
  }
  return (
    <div aria-hidden="true" className={`title-wide overflow-hidden bg-raised p-3 leading-none text-soft ${className}`}>
      {title}
    </div>
  );
}
