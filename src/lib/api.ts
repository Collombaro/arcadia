import { invoke as send, type InvokeArgs } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { tb } from "./i18n";

/** Campos em que o motor do app manda frases prontas, em português. */
const SENTENCES = new Set(["error", "message", "notice", "reason", "warnings", "portuguese", "drm", "yours"]);
/** Comandos que respondem com uma frase. */
const ANSWERS = new Set(["backup_saves", "restore_backup", "restore", "bridge", "import_folder"]);

function translated(value: unknown, sentence = false): unknown {
  if (typeof value === "string") return sentence ? tb(value) : value;
  if (Array.isArray(value)) return value.map((item) => translated(item, sentence));
  if (value && typeof value === "object") {
    return Object.fromEntries(
      Object.entries(value).map(([key, item]) => [key, translated(item, SENTENCES.has(key))]),
    );
  }
  return value;
}

/** O que resolve um erro, para virar botão. */
export type Fix = "login" | "disk" | "retry" | "verify" | "reinstall" | "program" | "update";

/** Um erro que o app sabe consertar. Como texto, é só a mensagem. */
export class Problem {
  constructor(
    readonly message: string,
    readonly fix: Fix | null,
  ) {}
  toString() {
    return this.message;
  }
}

/** Os erros do motor começam em minúscula, para caber no meio de uma frase. Na tela, eles abrem a frase. */
const opening = (message: string) => message.charAt(0).toUpperCase() + message.slice(1);

const refusal = (error: unknown) =>
  error && typeof error === "object" && "message" in error
    ? new Problem(opening(tb(String(error.message))), "fix" in error ? (error.fix as Fix | null) : null)
    : opening(tb(String(error)));

const invoke = <T>(command: string, args?: InvokeArgs): Promise<T> =>
  send<T>(command, args).then(
    (value) => translated(value, ANSWERS.has(command)) as T,
    (error) => Promise.reject(refusal(error)),
  );

export type Store = "steam" | "gog" | "epic" | "amazon" | "itch" | "manual";
export type CardSize = "small" | "medium" | "large";

export interface Theme {
  id: string;
  /** Do app: em português, traduzido na tela com `tb()`. Importado: como está no arquivo. */
  name: string;
  imported: boolean;
  base: "dark" | "light";
  scene: "meadow" | "aurora" | null;
  /** Variáveis CSS prontas, geradas pelo Rust. */
  vars: Record<string, string>;
}
export type Layout = "palco" | "estante" | "mesa" | "vitrine" | "painel";

export interface Copy {
  id: number;
  store: Store;
  installed: boolean;
  /** Cópias de outros membros da Família Steam. 0 é uma cópia sua. */
  family: number;
}

/** Um jogo com todas as versões que a pessoa tem dele. */
export interface Game {
  id: number;
  title: string;
  /** A versão que o botão Jogar usa. */
  versionId: number;
  versions: number;
  hiddenVersions: number;
  releaseYear: number | null;
  coverUrl: string | null;
  bannerUrl: string | null;
  heroUrl: string | null;
  lastPlayedAt: string | null;
  playedMinutes: number;
  /** Minutos para terminar, quando o IGDB sabe. */
  beatMinutes: number | null;
  favorite: boolean;
  hidden: boolean;
  /** Instalado há pouco e ainda não jogado desde então. */
  fresh: boolean;
  copies: Copy[];
}

export interface Version {
  id: number;
  title: string;
  kind: "main" | "edition" | "remaster" | "test" | "extra";
  releaseYear: number | null;
  heroUrl: string | null;
  lastPlayedAt: string | null;
  playedMinutes: number;
  hidden: boolean;
  pinned: boolean;
  copies: Copy[];
}

export type Sort = "name" | "recent" | "playtime" | "release" | "length";

/** O que a barra de filtros controla. */
export interface Filters {
  installed: boolean;
  favorite: boolean;
  hidden: boolean;
  year: number | null;
  genre: string | null;
  collection: string | null;
  /** Quanto falta para terminar, em minutos: do primeiro até antes do segundo. */
  length: [number, number] | null;
  sort: Sort;
}

export interface GameFilter extends Partial<Filters> {
  search: string;
  store: Store | null;
  /** Só o que é da Família Steam. */
  family?: boolean;
}

export interface Facets {
  years: number[];
  genres: string[];
  /** Coleções trazidas de outro programa. */
  collections: string[];
  lengths: boolean;
}

export interface Dlc {
  title: string;
  store: Store;
  /** A versão que ela é na biblioteca, quando veio como um jogo à parte. */
  version: number | null;
}

export interface MetadataStatus {
  igdb: boolean;
  /** Com a chave da própria pessoa, e não pelo servidor da Arcádia. */
  igdbOwn: boolean;
  running: boolean;
  done: number;
  total: number;
  error: string | null;
}

export interface LaunchCopy {
  copyId: number;
  store: Store;
  version: string;
  installed: boolean;
  /** Instalada, mas a pasta (ou o programa) não está mais onde estava. */
  missing: boolean;
  path: string | null;
  family: number;
  warnings: string[];
  /** Há saves arquivados de quando ela foi desinstalada. */
  archived: boolean;
}

/** Um jogo aberto, ou a caminho de abrir. */
export interface NowPlaying {
  copyId: number;
  game: number;
  store: Store;
  /** Falando com a loja, esperando o jogo aparecer ou com ele aberto. */
  phase: "calling" | "waiting" | "running";
  /** Segundos desde 1970. */
  since: number;
}

/** Onde um jogo ficaria e o espaço que ele pede. */
export interface Room {
  folder: string;
  /** `null`: o disco da pasta não está ligado. */
  drive: string | null;
  freeBytes: number | null;
  downloadBytes: number | null;
  diskBytes: number | null;
}

export interface RoomCandidate {
  copyId: number;
  title: string;
  store: Store;
  sizeBytes: number;
  savesBytes: number;
  /** O que o disco ganha: o tamanho, menos os saves se eles ficam nele. */
  freesBytes: number;
  lastPlayed: string | null;
  installedAt: string | null;
  /** Faz parte da proposta. */
  chosen: boolean;
}

export interface RoomPlan {
  drive: string;
  missingBytes: number;
  /** Do parado há mais tempo ao mais recente. */
  candidates: RoomCandidate[];
  /** Parados, mas sem saves achados. */
  withoutSaves: string[];
  /** Parados, mas sem espaço para guardar os saves antes de desinstalar. */
  savesTooBig: string[];
}

export interface Comparison {
  rows: {
    copyId: number;
    store: Store;
    version: string;
    installed: boolean;
    installedAt: string | null;
    sizeBytes: number | null;
    drm: string | null;
    cloudSave: boolean | null;
    features: string[];
  }[];
  portuguese: string | null;
  recommended: number | null;
  reason: string | null;
  notice: string | null;
  /** O PCGamingWiki não respondeu ao app, mas a página abre no navegador. */
  page: boolean;
}

export type ProjectDocument = "privacy" | "trademarks" | "license";
export type ImportSource = "steam" | "galaxy" | "playnite";

/** O que uma importação trouxe. */
export interface Imported {
  found: number;
  missing: number;
  favorites: number;
  hidden: number;
  collections: number;
  notes: number;
  hours: number;
}

export interface News {
  /** Da mais nova para a mais antiga. */
  items: {
    title: string;
    /** Segundos desde 1970. */
    date: number;
    excerpt: string;
    url: string;
  }[];
  /** Nome na Steam, quando o jogo foi achado lá pelo nome. */
  matched: string | null;
}

export type ModSource = "workshop" | "vortex" | "curseforge";

export interface Mod {
  name: string;
  source: ModSource;
  /** O número do item na Oficina Steam. */
  workshop: string | null;
  /** A instância do CurseForge. */
  instance: string | null;
}

export type ModSite = "workshop" | "nexus" | "curseforge";

/** Um mod do Nexus que a Arcádia baixou, ou está baixando. */
export interface ModDownload {
  id: number;
  /** O jogo da biblioteca, se a Arcádia souber qual é. */
  group: number | null;
  game: string;
  name: string | null;
  label: string | null;
  version: string | null;
  state: "running" | "done" | "failed";
  error: string | null;
  doneBytes: number;
  totalBytes: number | null;
}

export interface NexusStatus {
  /** Fica de fora das versões públicas até a Arcádia ser registrada no Nexus. */
  available: boolean;
  name: string | null;
  premium: boolean;
  /** Quem abre os links do botão "Mod Manager Download". */
  handler: { ours: boolean; other: string | null };
}

export interface Memory {
  shot: string | null;
  notes: { id: number; at: string; note: string }[];
  skip: boolean;
}

export interface SessionEnded {
  groupId: number;
  versionId: number;
  title: string;
}

export interface Download {
  id: number;
  /** O jogo na biblioteca. */
  game: number;
  title: string;
  store: Store;
  action: "install" | "update" | "verify";
  state: "queued" | "running" | "paused" | "done" | "failed" | "cancelled";
  progress: number;
  error: string | null;
  fix: Fix | null;
  /** Onde o jogo vai ficar. */
  folder: string;
  copyId: number;
  doneBytes: number | null;
  totalBytes: number | null;
  /** Quanto ocupa no disco. */
  diskBytes: number | null;
  /** Bytes por segundo. */
  speed: number | null;
  /** Segundos que faltam. */
  left: number | null;
  /** Quanto falta liberar no disco para caber. */
  missingBytes: number | null;
  waiting: Waiting | null;
}

/** Por que um download ainda não começou. */
export type Waiting =
  | { for: "game"; title: string }
  | { for: "hour"; minutes: number }
  | { for: "turn"; title: string };

export interface Drive {
  path: string;
  freeBytes: number;
}

export interface DownloadRules {
  /** Início e fim, em minutos desde a meia-noite. */
  window: [number, number] | null;
  pauseWhilePlaying: boolean;
}

export interface DiskEntry {
  copyId: number;
  /** O jogo na biblioteca. */
  game: number;
  title: string;
  store: Store;
  path: string;
  sizeBytes: number;
  lastPlayed: string | null;
  installedAt: string | null;
  idle: boolean;
}

export interface Removed {
  id: number;
  store: Store;
  title: string;
  removedAt: string;
  seen: boolean;
}

export interface GameKey {
  id: number;
  title: string;
  store: string;
  origin: string;
  expires: string | null;
  redeemed: boolean;
  expiring: boolean;
  expired: boolean;
  owned: boolean;
  /** A Arcádia sabe em que página a loja recebe a chave. */
  redeemable: boolean;
  /** Outra edição ou um nome parecido que a pessoa já tem. */
  similar: string | null;
}

export interface NewKey {
  title: string;
  store: string;
  origin: string;
  expires: string | null;
  code: string;
}

export interface Spending {
  totalCents: number;
  purchases: {
    id: number;
    title: string;
    store: string;
    cents: number;
    bought: string | null;
    centsPerHour: number | null;
  }[];
}

export interface Vaulted {
  folder: string | null;
  games: { copyId: number; title: string; files: number; bytes: number }[];
}

export interface VaultJob {
  title: string | null;
  file: number;
  files: number;
  done: number;
  total: number;
  message: string | null;
  error: string | null;
}

export interface BridgeTest {
  title: string;
  from: Store;
  to: Store;
  works: boolean;
}

export interface Candidate {
  /** A versão, e o jogo da biblioteca em que ela está. */
  id: number;
  game: number;
  title: string;
  year: number | null;
  stores: Store[];
}

export interface Review {
  duplicates: { groupId: number; title: string; stores: Store[] }[];
  /** Pares que podem ser o mesmo jogo. */
  suggestions: [Candidate, Candidate][];
}

export interface Owned {
  same: Candidate[];
  similar: Candidate[];
}

export interface GamePage {
  /** Quantos jogos o filtro encontra ao todo. */
  total: number;
  games: Game[];
}

export interface Shelves {
  fresh: Game[];
  recent: Game[];
  unplayed: Game[];
}

export interface LibrarySummary {
  total: number;
  /** Jogos que só a Família Steam tem, sem os ocultos. `null`: nenhum, nem oculto. */
  family: number | null;
  stores: StoreStatus[];
}

export interface StoreStatus {
  store: Store;
  games: number;
  connected: boolean;
  username: string | null;
  lastSyncAt: string | null;
  busy: boolean;
  error: string | null;
  fix: Fix | null;
}

export interface FoundStore {
  store: Store;
  /** Jogos dela instalados neste PC. */
  installed: number;
}

export interface Settings {
  cardSize: CardSize;
  /** O `id` de um `Theme`. */
  theme: string;
  layout: Layout;
  noScreenshots: boolean;
  noBackups: boolean;
  /** Não procura versão nova ao abrir. */
  noUpdateCheck: boolean;
  /** Moeda dos gastos, como "BRL". Vazio: a do idioma. */
  currency: string;
  /** Mostra no Discord o jogo aberto. */
  discordStatus: boolean;
}

export interface AppInfo {
  version: string;
  databasePath: string;
  schemaVersion: number;
}

/** O que acompanha um relato de problema. */
export interface ReportDraft {
  details: string;
  /** Os últimos erros, sem o nome da pessoa no Windows. */
  log: string;
}

export interface Report extends ReportDraft {
  text: string;
  contact: string;
}

export interface ToolStatus {
  name: string;
  store: Store;
  version: string | null;
  error: string | null;
}

export interface Scripts {
  before: string | null;
  after: string | null;
}

export interface Backup {
  /** Segundos desde 1970. */
  id: number;
  bytes: number;
  /** Guardada ao arquivar o jogo, com as configurações. */
  archived: boolean;
}

export interface Achievement {
  key: string;
  name: string;
  description: string | null;
  iconUrl: string | null;
  hidden: boolean;
  unlocked: boolean;
  unlockedAt: string | null;
}

export interface CopyAchievements {
  copyId: number;
  store: Store;
  version: string;
  updatedAt: string | null;
  items: Achievement[];
}

export interface AchievementsOverview {
  unlocked: number;
  total: number;
  complete: number;
  recent: { name: string; game: string; iconUrl: string | null; unlockedAt: string }[];
  closest: { groupId: number; title: string; unlocked: number; total: number }[];
}

export interface AchievementsProgress {
  running: boolean;
  done: number;
  total: number;
  failed: number;
}

export type Verdict = "ok" | "short" | "unknown";

export interface Requirements {
  lines: {
    part: "os" | "cpu" | "memory" | "gpu" | "disk";
    minimum: string | null;
    recommended: string | null;
    yours: string | null;
    minimumVerdict: Verdict;
    recommendedVerdict: Verdict;
  }[];
  text: string | null;
  /** De qual loja são os dados. */
  source: Store;
  matched: string | null;
}

export type Period = "week" | "month" | "year";

export interface Recap {
  from: string;
  to: string;
  minutes: number;
  /** Horas que só as lojas contaram, de sempre. */
  storeMinutes: number;
  previousMinutes: number;
  sessions: number;
  daysPlayed: number;
  gamesPlayed: number;
  newGames: number;
  achievements: number;
  longest: { title: string; minutes: number; day: string } | null;
  top: {
    groupId: number;
    title: string;
    coverUrl: string | null;
    minutes: number;
    sessions: number;
    new: boolean;
  }[];
  stores: [Store, number][];
  buckets: [string, number][];
  firstDay: string | null;
}

export interface PrState {
  /** É a Arcádia Teste. */
  available: boolean;
  /** O Client ID está preenchido. */
  configured: boolean;
  /** PR desta build. */
  running: number | null;
  /** O banco deste PR foi refeito nesta abertura. */
  recreated: boolean;
  login: "out" | "waiting" | "in";
  /** "ABCD-1234", só em "waiting". */
  loginCode: string | null;
  /** Por que o último login falhou. */
  error: string | null;
  build: null | {
    /** 0 é a develop. */
    number: number;
    /** Vazio para a develop. */
    title: string;
    phase: "building" | "downloading" | "ready" | "failed";
    /** Motivo da falha, ou o que falta para instalar. */
    error: string | null;
  };
}

export interface PullRequest {
  number: number;
  title: string;
  draft: boolean;
  headSha: string;
  updatedAt: string;
}

// Um método por comando de src-tauri/src/commands.rs.
export const api = {
  setLanguage: (language: string) => invoke<void>("set_language", { language }),
  randomGame: (filter: GameFilter, except: number | null) =>
    invoke<Game | null>("random_game", { filter, except }),
  recap: (period: Period, back: number) => invoke<Recap>("recap", { period, back }),
  mods: (id: number) => invoke<Mod[]>("mods", { id }),
  /** Baixados ou instalados. Olha só o banco e o disco. */
  hasMods: (id: number) => invoke<boolean>("has_mods", { id }),
  openWorkshop: (item: string) => invoke<void>("open_workshop", { item: Number(item) }),
  openModSite: (id: number, site: ModSite) => invoke<void>("open_mod_site", { id, site }),
  /** De um jogo ou, sem ele, todos. */
  modDownloads: (id: number | null) => invoke<ModDownload[]>("mod_downloads", { id }),
  /** Diz de qual jogo são os mods. Recebe uma versão dele. */
  assignMod: (id: number, version: number) => invoke<void>("assign_mod", { id, version }),
  discardMod: (id: number) => invoke<void>("discard_mod", { id }),
  revealMod: (id: number) => invoke<void>("reveal_mod", { id }),
  openModPage: (id: number) => invoke<void>("open_mod_page", { id }),
  /** O link do Nexus que acabou de chegar. Só responde uma vez por link. */
  modArrival: () => invoke<{ error: string | null } | null>("mod_arrival"),
  nexusStatus: () => invoke<NexusStatus>("nexus_status"),
  connectNexus: (key: string) => invoke<void>("connect_nexus", { key }),
  disconnectNexus: () => invoke<void>("disconnect_nexus"),
  receiveNexusLinks: (on: boolean) => invoke<void>("receive_nexus_links", { on }),
  openNexusKeys: () => invoke<void>("open_nexus_keys"),
  importLibrary: (source: ImportSource) => invoke<Imported | null>("import_library", { source }),
  news: (id: number) => invoke<News>("news", { id }),
  openNews: (url: string) => invoke<void>("open_news", { url }),
  requirements: (id: number, store: Store | null) =>
    invoke<Requirements>("requirements", { id, store }),
  achievements: (id: number) => invoke<CopyAchievements[]>("achievements", { id }),
  refreshAchievements: (id: number) => invoke<void>("refresh_achievements", { id }),
  achievementsOverview: () => invoke<AchievementsOverview>("achievements_overview"),
  achievementsProgress: () => invoke<AchievementsProgress>("achievements_progress"),
  refreshAllAchievements: () => invoke<void>("refresh_all_achievements"),
  scripts: (id: number) => invoke<Scripts>("scripts", { id }),
  saveScripts: (id: number, scripts: Scripts) => invoke<void>("save_scripts", { id, scripts }),
  backupSaves: (copy: number) => invoke<string>("backup_saves", { copy }),
  saveBackups: (copy: number) => invoke<Backup[]>("save_backups", { copy }),
  restoreBackup: (copy: number, id: number) => invoke<string>("restore_backup", { copy, id }),
  backupsSize: () => invoke<number>("backups_size"),
  pickProgram: () => invoke<string | null>("pick_program"),
  addManualGame: (title: string, program: string) =>
    invoke<void>("add_manual_game", { title, program }),
  replaceProgram: (copy: number, program: string) =>
    invoke<void>("replace_program", { copy, program }),
  renameManualGame: (copy: number, title: string) =>
    invoke<void>("rename_manual_game", { copy, title }),
  removeManualGame: (copy: number) => invoke<void>("remove_manual_game", { copy }),
  appInfo: () => invoke<AppInfo>("app_info"),
  checkUpdate: () => invoke<{ version: string; local: boolean } | null>("check_update"),
  installUpdate: () => invoke<void>("install_update"),
  openReleaseNotes: () => invoke<void>("open_release_notes"),
  librarySummary: () => invoke<LibrarySummary>("library_summary"),
  listGames: (filter: GameFilter, offset: number, limit: number) =>
    invoke<GamePage>("list_games", { filter, offset, limit }),
  getGame: (id: number, store: Store | null) => invoke<Game | null>("get_game", { id, store }),
  libraryShelves: (store: Store | null) => invoke<Shelves>("library_shelves", { store }),
  libraryFacets: () => invoke<Facets>("library_facets"),
  gameVersions: (id: number) => invoke<Version[]>("game_versions", { id }),
  setFavorite: (id: number, value: boolean) => invoke<void>("set_favorite", { id, value }),
  setHidden: (id: number, value: boolean) => invoke<void>("set_hidden", { id, value }),
  setVersionHidden: (version: number, value: boolean) =>
    invoke<void>("set_version_hidden", { version, value }),
  pinVersion: (version: number, value: boolean) => invoke<void>("pin_version", { version, value }),
  /** Recebe uma versão de cada jogo e devolve o jogo que ficou. */
  joinGames: (version: number, other: number) =>
    invoke<number | null>("join_games", { version, other }),
  splitVersion: (version: number) => invoke<void>("split_version", { version }),
  keepApart: (version: number, other: number) => invoke<void>("keep_apart", { version, other }),
  review: () => invoke<Review>("review"),
  owned: (title: string) => invoke<Owned>("owned", { title }),
  gameDlcs: (id: number) => invoke<Dlc[]>("game_dlcs", { id }),
  metadataStatus: () => invoke<MetadataStatus>("metadata_status"),
  saveIgdb: (id: string, secret: string) => invoke<void>("save_igdb", { id, secret }),
  removeIgdb: () => invoke<void>("remove_igdb"),
  refreshMetadata: () => invoke<void>("refresh_metadata"),
  coverOptions: (version: number) => invoke<string[]>("cover_options", { version }),
  setCover: (version: number, url: string | null) => invoke<void>("set_cover", { version, url }),
  /** `false` se a pessoa não escolher nenhuma imagem. */
  pickCover: (version: number) => invoke<boolean>("pick_cover", { version }),
  gameCopies: (id: number) => invoke<LaunchCopy[]>("game_copies", { id }),
  play: (copy: number) => invoke<void>("play", { copy }),
  compareCopies: (id: number) => invoke<Comparison>("compare_copies", { id }),
  openWikiPage: (id: number) => invoke<void>("open_wiki_page", { id }),
  playing: () => invoke<NowPlaying[]>("playing"),
  addNote: (version: number, note: string) => invoke<void>("add_note", { version, note }),
  /** Um texto vazio apaga a nota. */
  editNote: (id: number, note: string) => invoke<void>("edit_note", { id, note }),
  deleteShot: (id: number) => invoke<void>("delete_shot", { id }),
  skipNotes: (id: number, value: boolean) => invoke<void>("skip_notes", { id, value }),
  gameMemory: (id: number) => invoke<Memory>("game_memory", { id }),
  /** Sem `drive`, instala na pasta da loja. */
  enqueue: (copy: number, action: Download["action"], drive: string | null = null) =>
    invoke<void>("enqueue", { copy, action, drive }),
  clearDownloads: () => invoke<void>("clear_downloads"),
  room: (copy: number) => invoke<Room | null>("room", { copy }),
  /** Pergunta o tamanho à loja. `true` se `room` tem algo novo. */
  lookUpSize: (copy: number) => invoke<boolean>("look_up_size", { copy }),
  pickFolder: (start: string | null) => invoke<string | null>("pick_folder", { start }),
  /** O jogo saiu deste PC por fora da Arcádia. */
  forgetInstall: (copy: number) => invoke<void>("forget_install", { copy }),
  downloads: () => invoke<Download[]>("downloads"),
  setDownload: (id: number, state: "paused" | "queued" | "cancelled") =>
    invoke<void>("set_download", { id, state }),
  drives: () => invoke<Drive[]>("drives"),
  moveDownload: (id: number, drive: string) => invoke<void>("move_download", { id, drive }),
  reinstall: (copy: number) => invoke<void>("reinstall", { copy }),
  openSteamDownloads: () => invoke<void>("open_steam_downloads"),
  /** Devolvem quantos bytes foram liberados, quando dá para medir. */
  uninstall: (copy: number) => invoke<number | null>("uninstall", { copy }),
  archive: (copy: number) => invoke<number | null>("archive", { copy }),
  /** O que arquivar para a instalação caber. `null` se cabe ou não dá para saber. */
  makeRoom: (copy: number) => invoke<RoomPlan | null>("make_room", { copy }),
  importFolder: (copy: number, path: string) => invoke<string>("import_folder", { copy, path }),
  restore: (copy: number) => invoke<string>("restore", { copy }),
  bridge: (from: number, to: number) => invoke<string>("bridge", { from, to }),
  disk: () => invoke<DiskEntry[]>("disk"),
  downloadRules: () => invoke<DownloadRules>("download_rules"),
  saveDownloadRules: (rules: DownloadRules) => invoke<void>("save_download_rules", { rules }),
  installDirs: () => invoke<[Store, string][]>("install_dirs"),
  setInstallDir: (store: Store, path: string) => invoke<void>("set_install_dir", { store, path }),
  removed: () => invoke<Removed[]>("removed"),
  markRemovedSeen: () => invoke<void>("mark_removed_seen"),
  forgetRemoved: (id: number) => invoke<void>("forget_removed", { id }),
  keys: () => invoke<GameKey[]>("keys"),
  addKey: (key: NewKey) => invoke<void>("add_key", { key }),
  keyCode: (id: number) => invoke<string>("key_code", { id }),
  setKeyRedeemed: (id: number, redeemed: boolean) =>
    invoke<void>("set_key_redeemed", { id, redeemed }),
  deleteKey: (id: number) => invoke<void>("delete_key", { id }),
  openRedeemPage: (store: string) => invoke<void>("open_redeem_page", { store }),
  spending: () => invoke<Spending>("spending"),
  addPurchase: (title: string, store: string, cents: number, bought: string | null) =>
    invoke<void>("add_purchase", { title, store, cents, bought }),
  deletePurchase: (id: number) => invoke<void>("delete_purchase", { id }),
  vault: () => invoke<Vaulted>("vault"),
  setVaultDir: (path: string) => invoke<void>("set_vault_dir", { path }),
  vaultJob: () => invoke<VaultJob>("vault_job"),
  vaultTask: (task: "save" | "update" | "verify", copy: number | null) =>
    invoke<void>("vault_task", { task, copy }),
  stopVault: () => invoke<void>("stop_vault"),
  /** Apaga os instaladores guardados e devolve os bytes liberados. */
  deleteVaulted: (copy: number) => invoke<number>("delete_vaulted", { copy }),
  markBridge: (from: number, to: number, works: boolean) =>
    invoke<void>("mark_bridge", { from, to, works }),
  bridgeTests: () => invoke<BridgeTest[]>("bridge_tests"),
  readLog: () => invoke<string>("read_log"),
  reportDraft: () => invoke<ReportDraft>("report_draft"),
  sendReport: (report: Report) => invoke<void>("send_report", { report }),
  logError: (message: string) => invoke<void>("log_ui_error", { message }),
  themes: () => invoke<Theme[]>("list_themes"),
  getSettings: () => invoke<Settings>("get_settings"),
  saveSettings: (settings: Settings) => invoke<void>("save_settings", { settings }),
  checkTools: () => invoke<ToolStatus[]>("check_tools"),
  checkCredentials: () => invoke<void>("check_credentials"),
  openDataFolder: () => invoke<void>("open_data_folder"),
  openDocument: (document: ProjectDocument, portuguese: boolean) =>
    invoke<void>("open_document", { document, portuguese }),
  detectStores: () => invoke<FoundStore[]>("detect_stores"),
  detectSteam: () => invoke<{ id: string; name: string } | null>("detect_steam"),
  openSteamKeyPage: () => invoke<void>("open_steam_key_page"),
  connectSteam: (key: string, profile: string) => invoke<void>("connect_steam", { key, profile }),
  openEpicLogin: () => invoke<void>("open_epic_login"),
  connectEpic: (code: string) => invoke<void>("connect_epic", { code }),
  /** `false` se a janela de login for fechada antes do fim. */
  connectStore: (store: Store) => invoke<boolean>("connect_store", { store }),
  showLogin: () => invoke<void>("show_login"),
  cancelLogin: () => invoke<void>("cancel_login"),
  disconnectStore: (store: Store) => invoke<void>("disconnect_store", { store }),
  syncLibrary: (store: Store | null) => invoke<void>("sync_library", { store }),
  prState: () => invoke<PrState>("pr_state"),
  prLogin: () => invoke<void>("pr_login"),
  prLogout: () => invoke<void>("pr_logout"),
  listPrs: () => invoke<PullRequest[]>("list_prs"),
  testPr: (number: number, headSha: string) => invoke<void>("test_pr", { number, headSha }),
  cancelPrBuild: () => invoke<void>("cancel_pr_build"),
  installPrBuild: () => invoke<void>("install_pr_build"),
  returnToDevelop: () => invoke<void>("return_to_develop"),
  openGithub: (page: "login" | "pr" | "run", number: number) => invoke<void>("open_github", { page, number }),
};

/** Contas, jogos ou o andamento de uma sincronização mudaram. */
export function onLibraryChanged(callback: () => void): () => void {
  const unlisten = listen("library-changed", callback);
  return () => void unlisten.then((stop) => stop());
}

export function onSessionEnded(callback: (session: SessionEnded) => void): () => void {
  const unlisten = listen<SessionEnded>("session-ended", (event) => callback(event.payload));
  return () => void unlisten.then((stop) => stop());
}

export function onDownloadsChanged(callback: () => void): () => void {
  const unlisten = listen("downloads-changed", callback);
  return () => void unlisten.then((stop) => stop());
}

export function onPlayingChanged(callback: () => void): () => void {
  const unlisten = listen("playing-changed", callback);
  return () => void unlisten.then((stop) => stop());
}

export function onVaultChanged(callback: () => void): () => void {
  const unlisten = listen("offline-changed", callback);
  return () => void unlisten.then((stop) => stop());
}

export function onModsChanged(callback: () => void): () => void {
  const unlisten = listen("mods-changed", callback);
  return () => void unlisten.then((stop) => stop());
}

/** Chegou um link do Nexus. */
export function onModArrived(callback: () => void): () => void {
  const unlisten = listen("mod-arrived", callback);
  return () => void unlisten.then((stop) => stop());
}
