import { ChevronDown, X } from "lucide-react";
import { useEffect, useId, useRef, useState, type KeyboardEvent } from "react";
import { t } from "../lib/i18n";

interface Props<T extends string | number> {
  label: string;
  value: T | null;
  options: { value: T; label: string }[];
  /** `null` é "qualquer um". Sem isto, sempre há uma opção escolhida. */
  onClear?: () => void;
  onChange: (value: T) => void;
  /** Digitar filtra as opções, para as listas compridas. */
  typed?: boolean;
  /** A lista abre alinhada à direita do botão. */
  right?: boolean;
}

const plain = (text: string) => text.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();

/** Escolha de uma opção numa lista. Apagar com Backspace volta para "qualquer um". */
export function Dropdown<T extends string | number>(props: Props<T>) {
  const { label, value, options, onClear, onChange, typed, right } = props;
  const [open, setOpen] = useState(false);
  const [text, setText] = useState("");
  const [index, setIndex] = useState(0);
  const box = useRef<HTMLDivElement>(null);
  const button = useRef<HTMLButtonElement>(null);
  const list = useRef<HTMLUListElement>(null);
  const id = useId();

  const chosen = options.find((option) => option.value === value);
  const shown = text ? options.filter((option) => plain(option.label).includes(plain(text))) : options;
  const clearable = chosen && onClear;

  useEffect(() => {
    if (!open) return;
    const click = (e: MouseEvent) => {
      if (!box.current?.contains(e.target as Node)) setOpen(false);
    };
    document.addEventListener("mousedown", click);
    return () => document.removeEventListener("mousedown", click);
  }, [open]);

  useEffect(() => {
    if (open) list.current?.children[index]?.scrollIntoView({ block: "nearest" });
  }, [open, index]);

  function show(start = "") {
    setText(start);
    setIndex(start ? 0 : Math.max(0, options.findIndex((option) => option.value === value)));
    setOpen(true);
  }

  function close() {
    setOpen(false);
    button.current?.focus();
  }

  function pick(option?: { value: T }) {
    if (!option) return;
    onChange(option.value);
    close();
  }

  function keyDown(e: KeyboardEvent) {
    if (e.key === "Backspace" || e.key === "Delete") {
      // Com algo digitado, apaga o texto; sem nada, tira o filtro.
      if (open && text) return;
      if (clearable) onClear();
    } else if (!open) {
      if (e.key === "ArrowDown") show();
      else if (typed && e.key.length === 1 && e.key !== " " && !e.ctrlKey && !e.altKey && !e.metaKey) show(e.key);
      else return;
    } else if (e.key === "ArrowDown") setIndex(Math.min(shown.length - 1, index + 1));
    else if (e.key === "ArrowUp") setIndex(Math.max(0, index - 1));
    else if (e.key === "Enter" || (e.key === " " && !typed)) pick(shown[index]);
    else if (e.key === "Escape") close();
    else if (e.key === "Tab") return setOpen(false);
    else return;
    e.preventDefault();
  }

  return (
    <div ref={box} className="relative flex" onKeyDown={keyDown}>
      <button
        ref={button}
        type="button"
        aria-haspopup="listbox"
        aria-expanded={open}
        onClick={() => (open ? close() : show())}
        className={`control ${clearable ? "control-on pr-1" : open ? "bg-raised text-ink" : ""}`}
      >
        {clearable ? "" : `${label}${chosen ? ": " : ""}`}
        {chosen && <span className={clearable ? "" : "text-ink"}>{chosen.label}</span>}
        {!clearable && <ChevronDown aria-hidden="true" className="-mr-1 size-4" strokeWidth={1.75} />}
      </button>
      {clearable && (
        <button
          type="button"
          aria-label={t("Tirar o filtro {label}", { label: label.toLowerCase() })}
          onClick={onClear}
          className="control control-on px-1.5"
        >
          <X aria-hidden="true" className="size-4" strokeWidth={1.75} />
        </button>
      )}
      {open && (
        <div
          className={`absolute top-full z-20 mt-1 w-max min-w-full border border-line bg-panel ${right ? "right-0" : "left-0"}`}
        >
          {typed && (
            <input
              autoFocus
              role="combobox"
              aria-expanded
              aria-controls={id}
              aria-activedescendant={shown[index] && `${id}-${index}`}
              aria-label={label}
              value={text}
              onChange={(e) => {
                setText(e.target.value);
                setIndex(0);
              }}
              placeholder={t("Digite para achar")}
              spellCheck={false}
              className="block w-44 border-b border-edge bg-raised px-3 py-1.5 outline-none placeholder:text-soft focus:border-ink"
            />
          )}
          <ul ref={list} id={id} role="listbox" aria-label={label} className="max-h-72 overflow-y-auto py-1">
            {shown.map((option, i) => (
              <li
                key={option.value}
                id={`${id}-${i}`}
                role="option"
                aria-selected={option.value === value}
                onPointerMove={() => i !== index && setIndex(i)}
                onClick={() => pick(option)}
                className={`px-3 py-1 whitespace-nowrap ${i === index ? "bg-raised" : ""} ${
                  option.value === value ? "font-semibold text-ink" : "text-soft"
                }`}
              >
                {option.label}
              </li>
            ))}
          </ul>
          {shown.length === 0 && <p className="px-3 pb-2 text-soft">{t("Nada com esse nome")}</p>}
        </div>
      )}
    </div>
  );
}
