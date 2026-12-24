import type { Candidate } from "../lib/api";
import { storeNames } from "../lib/format";
import { TextButton } from "./Page";

/** Um jogo da biblioteca numa linha, com as lojas e o ano. */
export function CandidateLine({ item, onOpen }: { item: Candidate; onOpen?: (game: number) => void }) {
  return (
    <div className="text-narrow flex items-baseline gap-3">
      <span className="font-medium">
        {onOpen ? <TextButton onClick={() => onOpen(item.game)}>{item.title}</TextButton> : item.title}
      </span>
      <span className="shrink-0 text-sm text-soft">
        {storeNames(item.stores)}
        {item.year && `, ${item.year}`}
      </span>
    </div>
  );
}
