import { useEffect, useState } from "react";
import { api, onModsChanged } from "./api";

/** O que já se sabe, para o link não aparecer depois dos outros a cada visita. */
const known = new Map<number, boolean>();

/** Passar rápido pelas capas não pode varrer a pasta de cada jogo. */
const WAIT = 250;

/** O jogo tem mods, baixados ou instalados? */
export function useHasMods(game: number, revision: number): boolean {
  const [, redraw] = useState(0);
  useEffect(() => {
    let current = true;
    const keep = (has: boolean) => {
      if (known.get(game) === has) return;
      known.set(game, has);
      if (current) redraw((n) => n + 1);
    };
    const read = () => void api.hasMods(game).then(keep, () => {});
    const timer = setTimeout(read, WAIT);
    // Um download avisa muitas vezes: olha o banco, e o disco só se a resposta mudar.
    const stop = onModsChanged(
      () =>
        void api.modDownloads(game).then(
          (list) => {
            if (list.length) keep(true);
            else if (known.get(game)) read();
          },
          () => {},
        ),
    );
    return () => {
      current = false;
      clearTimeout(timer);
      stop();
    };
  }, [game, revision]);
  return known.get(game) ?? false;
}
