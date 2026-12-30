import { ChevronLeft, ChevronRight } from "lucide-react";
import { useState } from "react";
import type { Facets, Filters, Sort } from "../lib/api";
import { locale, t, tb } from "../lib/i18n";
import { useGamepad, type Device } from "../lib/useGamepad";
import { ButtonIcon } from "./ButtonIcon";
import { LENGTHS, SORT } from "./FilterBar";

interface Row {
  label: string;
  /** O que cada valor muda no filtro. O primeiro é o de não filtrar. */
  options: { label: string; change: Partial<Filters> }[];
  current: number;
}

interface Props {
  filters: Filters;
  facets: Facets;
  /** Quantos jogos sobraram. */
  total: number;
  onChange: (filters: Filters) => void;
  onClear: () => void;
  onClose: () => void;
  /** Põe a lista em ordem de nome e vai para a letra. */
  onLetter: (letter: string) => void;
  device: Device;
  onDevice: (device: Device) => void;
}

const LETTERS = ["#", ..."ABCDEFGHIJKLMNOPQRSTUVWXYZ"];

/**
 * Os filtros da Vitrine. Cima e baixo escolhem a linha, os lados trocam o valor, e
 * a lista ao lado muda na hora.
 */
export function VitrineFilters({ filters, facets, total, onChange, onClear, onClose, onLetter, device, onDevice }: Props) {
  const genres = [...facets.genres].sort((a, b) => tb(a).localeCompare(tb(b), locale));
  const sorts = (Object.keys(SORT) as Sort[]).filter((sort) => sort !== "length" || facets.lengths);
  const rows: Row[] = [
    {
      label: t("Mostrar"),
      options: [
        { label: t("Todos"), change: { installed: false, favorite: false } },
        { label: t("Instalados"), change: { installed: true, favorite: false } },
        { label: t("Favoritos"), change: { installed: false, favorite: true } },
      ],
      current: filters.installed ? 1 : filters.favorite ? 2 : 0,
    },
    {
      label: t("Gênero"),
      options: [
        { label: t("Todos"), change: { genre: null } },
        ...genres.map((genre) => ({ label: tb(genre), change: { genre } })),
      ],
      current: filters.genre === null ? 0 : genres.indexOf(filters.genre) + 1,
    },
    {
      label: t("Coleção"),
      options: [
        { label: t("Todos"), change: { collection: null } },
        ...facets.collections.map((collection) => ({ label: collection, change: { collection } })),
      ],
      current: filters.collection === null ? 0 : facets.collections.indexOf(filters.collection) + 1,
    },
    {
      label: t("Tempo para zerar"),
      options: [
        { label: t("Todos"), change: { length: null } },
        ...LENGTHS.map(([label, length]) => ({ label, change: { length } })),
      ],
      current: LENGTHS.findIndex(([, range]) => String(range) === String(filters.length)) + 1,
    },
    {
      label: t("Ordem"),
      options: sorts.map((sort) => ({ label: SORT[sort], change: { sort } })),
      current: sorts.indexOf(filters.sort),
    },
  ].filter((row) => row.options.length > 1 && (row.label !== t("Tempo para zerar") || facets.lengths));
  const actions = [
    { label: t("Limpar filtros"), run: onClear },
    { label: total === 1 ? t("Ver 1 jogo") : t("Ver {total} jogos", { total }), run: onClose },
  ];
  const [at, setAt] = useState(0);
  const [letter, setLetter] = useState(1);

  // A letra não é um filtro: a lista continua inteira e só anda até ela.
  rows.push({
    label: t("Ir para a letra"),
    options: LETTERS.map((label) => ({ label, change: { sort: "name" } })),
    current: letter,
  });
  const jump = rows.length - 1;

  function turn(row: Row, by: number) {
    const next = (row.current + by + row.options.length) % row.options.length;
    if (row === rows[jump]) {
      setLetter(next);
      return onLetter(LETTERS[next]);
    }
    onChange({ ...filters, ...row.options[next].change });
  }

  useGamepad((press, from) => {
    onDevice(from);
    const last = rows.length + actions.length - 1;
    const row = rows[at];
    if (press === "up") setAt(at === 0 ? last : at - 1);
    else if (press === "down") setAt(at === last ? 0 : at + 1);
    else if (press === "left" && row) turn(row, -1);
    else if (press === "right" && row) turn(row, 1);
    else if (press === "a") row ? turn(row, 1) : actions[at - rows.length].run();
    else if (press === "b") onClose();
  });

  return (
    <aside
      aria-label={t("Filtros")}
      className="vitrine-panel absolute inset-y-0 left-0 z-10 flex w-[38rem] max-w-[80vw] flex-col justify-center overflow-y-auto p-8 text-2xl [backdrop-filter:var(--popover-blur)] [background:var(--popover-fill)] [box-shadow:var(--popover-shadow)]"
    >
      <h2 className="title-wide pb-6 text-3xl">{t("Filtros")}</h2>
      <ul>
        {rows.map((row, index) => (
          <li
            key={row.label}
            aria-current={index === at}
            onPointerEnter={() => setAt(index)}
            className={`flex items-center justify-between gap-4 rounded-(--control-radius) px-4 py-2 ${index === at ? "bg-raised" : ""}`}
          >
            <span className="w-52 shrink-0 text-soft">{row.label}</span>
            <span className="flex min-w-0 flex-1 items-center gap-1">
              <Arrow label={t("Anterior")} onClick={() => turn(row, -1)}>
                <ChevronLeft className="size-5" />
              </Arrow>
              <span aria-live="polite" className="min-w-0 flex-1 truncate text-center font-medium">
                {row.options[row.current]?.label}
              </span>
              <Arrow label={t("Próximo")} onClick={() => turn(row, 1)}>
                <ChevronRight className="size-5" />
              </Arrow>
            </span>
          </li>
        ))}
      </ul>
      <div className="pt-6">
        {actions.map((action, i) => (
          <button
            key={i}
            type="button"
            tabIndex={-1}
            onPointerEnter={() => setAt(rows.length + i)}
            onClick={action.run}
            className={`block w-full rounded-(--control-radius) px-4 py-2 text-left font-medium ${rows.length + i === at ? "bg-raised" : ""}`}
          >
            {action.label}
          </button>
        ))}
      </div>
      <ul className="flex flex-wrap gap-x-6 gap-y-1 px-4 pt-6 text-soft">
        {(
          [
            ["sides", t("trocar")],
            ["a", t("escolher")],
            ["b", t("fechar")],
          ] as const
        ).map(([button, does]) => (
          <li key={button} className="flex items-center gap-2">
            <ButtonIcon action={button} device={device} /> {does}
          </li>
        ))}
      </ul>
    </aside>
  );
}

function Arrow({ label, onClick, children }: { label: string; onClick: () => void; children: React.ReactNode }) {
  return (
    <button type="button" tabIndex={-1} aria-label={label} onClick={onClick} className="p-1 text-soft hover:text-ink">
      {children}
    </button>
  );
}
