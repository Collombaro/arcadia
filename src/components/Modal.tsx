import { useEffect, useRef, type ReactNode } from "react";

interface Props {
  label: string;
  /** Também com Esc ou um clique fora. */
  onClose: () => void;
  children: ReactNode;
}

/** Janela sobre o app, para o que precisa de espaço. */
export function Modal({ label, onClose, children }: Props) {
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    dialog.current?.showModal();
    // O foco começa na janela, e não num botão qualquer dela.
    dialog.current?.focus();
  }, []);
  return (
    <dialog
      ref={dialog}
      tabIndex={-1}
      aria-label={label}
      onClose={onClose}
      onMouseDown={(e) => e.target === dialog.current && dialog.current.close()}
      className="m-auto w-[min(60rem,calc(100vw-4rem))] border border-line bg-panel text-ink outline-none [--control:var(--raised)] backdrop:bg-black/70"
    >
      {children}
    </dialog>
  );
}
