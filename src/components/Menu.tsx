import { ChevronDown } from "lucide-react";
import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { TextButton } from "./Page";

export interface MenuItem {
  label: string;
  run: () => void;
}

/** O que se usa menos, atrás de um botão só. Setas, Enter e Esc também valem. */
export function Menu({ label, items }: { label: string; items: MenuItem[] }) {
  const [open, setOpen] = useState(false);
  const box = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    box.current?.querySelector<HTMLElement>("[role=menuitem]")?.focus();
    const click = (e: MouseEvent) => {
      if (!box.current?.contains(e.target as Node)) setOpen(false);
    };
    document.addEventListener("mousedown", click);
    return () => document.removeEventListener("mousedown", click);
  }, [open]);

  function close() {
    setOpen(false);
    box.current?.querySelector("button")?.focus();
  }

  function keyDown(e: KeyboardEvent) {
    if (!open) return;
    if (e.key === "Escape") close();
    else if (e.key === "Tab") return setOpen(false);
    else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      const all = [...box.current!.querySelectorAll<HTMLElement>("[role=menuitem]")];
      const at = all.indexOf(document.activeElement as HTMLElement);
      all[(at + (e.key === "ArrowDown" ? 1 : -1) + all.length) % all.length]?.focus();
    } else return;
    e.preventDefault();
    e.stopPropagation();
  }

  return (
    <div ref={box} className="relative" onKeyDown={keyDown}>
      <TextButton open={open} onClick={() => (open ? close() : setOpen(true))}>
        {label}
        <ChevronDown aria-hidden="true" className="ml-0.5 inline size-4" strokeWidth={1.75} />
      </TextButton>
      {open && (
        <ul role="menu" aria-label={label} className="popover absolute top-full left-0 z-20 mt-1 min-w-48 px-[min(var(--popover-radius),5px)] py-1">
          {items.map((item) => (
            <li key={item.label} role="none">
              <button
                type="button"
                role="menuitem"
                onClick={() => {
                  setOpen(false);
                  item.run();
                }}
                className="block w-full rounded-(--control-radius) px-4 py-1.5 text-left whitespace-nowrap -outline-offset-2 hover:bg-raised"
              >
                {item.label}
              </button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
