import type { ReactNode } from "react";
import type { Facets, Filters, Sort } from "../lib/api";
import { locale, t, tb } from "../lib/i18n";
import { Dropdown } from "./Dropdown";
import { TextButton } from "./Page";

export const SORT: Record<Sort, string> = {
  name: t("Nome"),
  recent: t("Última vez jogado"),
  playtime: t("Horas jogadas"),
  release: t("Lançamento"),
  length: t("Mais curtos"),
};

/** Quanto falta para terminar, em minutos. O que já foi jogado desconta. */
export const LENGTHS: [string, [number, number]][] = [
  [t("Até 2 h"), [1, 121]],
  [t("Até 5 h"), [1, 301]],
  [t("Até 10 h"), [1, 601]],
  [t("Até 20 h"), [1, 1201]],
  ["20 a 40 h", [1201, 2400]],
  [t("Mais de 40 h"), [2400, 1000000]],
];

interface Props {
  filters: Filters;
  onChange: (filters: Filters) => void;
  /** Tira todos os filtros. Só existe quando há algum. */
  onClear?: () => void;
  facets: Facets;
  /** Numa coluna estreita os botões seguem em linha com os do lado. */
  narrow?: boolean;
}

export function FilterBar({ filters, onChange, onClear, facets, narrow }: Props) {
  const set = (change: Partial<Filters>) => onChange({ ...filters, ...change });
  const genres = facets.genres
    .map((genre) => ({ value: genre, label: tb(genre) }))
    .sort((a, b) => a.label.localeCompare(b.label, locale));
  const length = LENGTHS.findIndex(([, range]) => String(range) === String(filters.length));
  return (
    <div className={narrow ? "contents" : "flex flex-1 flex-wrap items-center gap-1.5"}>
      <Toggle on={filters.installed} onChange={(installed) => set({ installed })}>
        {t("Instalados")}
      </Toggle>
      <Toggle on={filters.favorite} onChange={(favorite) => set({ favorite })}>
        {t("Favoritos")}
      </Toggle>
      <Toggle on={filters.hidden} onChange={(hidden) => set({ hidden })}>
        {t("Ocultos")}
      </Toggle>
      {facets.years.length > 0 && (
        <Dropdown
          typed
          label={t("Ano")}
          value={filters.year}
          options={facets.years.map((year) => ({ value: year, label: String(year) }))}
          onChange={(year) => set({ year })}
          onClear={() => set({ year: null })}
        />
      )}
      {genres.length > 0 && (
        <Dropdown
          typed
          label={t("Gênero")}
          value={filters.genre}
          options={genres}
          onChange={(genre) => set({ genre })}
          onClear={() => set({ genre: null })}
        />
      )}
      {facets.collections.length > 0 && (
        <Dropdown
          typed
          label={t("Coleção")}
          value={filters.collection}
          options={facets.collections.map((collection) => ({ value: collection, label: collection }))}
          onChange={(collection) => set({ collection })}
          onClear={() => set({ collection: null })}
        />
      )}
      {facets.lengths && (
        <Dropdown
          label={t("Tempo para zerar")}
          value={length < 0 ? null : length}
          options={LENGTHS.map(([label], value) => ({ value, label }))}
          onChange={(index) => set({ length: LENGTHS[index][1] })}
          onClear={() => set({ length: null })}
        />
      )}
      {onClear && (
        <span className="px-1.5">
          <TextButton onClick={onClear}>{t("Limpar")}</TextButton>
        </span>
      )}
      <div className={narrow ? "" : "ml-auto"}>
        <Dropdown
          right={!narrow}
          label={t("Ordem")}
          value={filters.sort}
          options={(Object.keys(SORT) as Sort[])
            .filter((sort) => sort !== "length" || facets.lengths)
            .map((sort) => ({ value: sort, label: SORT[sort] }))}
          onChange={(sort) => set({ sort })}
        />
      </div>
    </div>
  );
}

export function Toggle(props: { on: boolean; onChange: (on: boolean) => void; children: ReactNode }) {
  return (
    <button
      type="button"
      aria-pressed={props.on}
      onClick={() => props.onChange(!props.on)}
      className={`control ${props.on ? "control-on" : ""}`}
    >
      {props.children}
    </button>
  );
}
