import { api, onPlayingChanged, type NowPlaying, type Store } from "./api";
import { shared } from "./shared";

const usePlayingList = shared<NowPlaying[]>(api.playing, onPlayingChanged, []);

/** O jogo aberto ou abrindo. */
export function usePlaying(game: number, store: Store | null = null): NowPlaying | undefined {
  return usePlayingList((list) => list.find((item) => item.game === game && (!store || item.store === store)));
}
