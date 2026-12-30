import type { ReactNode } from "react";

/** Páginas de ajuste: rótulo à esquerda, conteúdo à direita. */
export function Page({ title, wide, children }: { title: string; /** Usa a largura toda. */ wide?: boolean; children: ReactNode }) {
  return (
    <div className={`sheet m-(--inset) px-gutter pt-8 pb-12 ${wide ? "" : "max-w-4xl"}`}>
      <h1 className="title-wide text-3xl">{title}</h1>
      {children}
    </div>
  );
}

export function Section(props: { title: string; hint?: string; children: ReactNode }) {
  return (
    // Onde há pouco espaço, o rótulo vai para cima do conteúdo.
    <section className="@container mt-8 border-t border-line pt-4">
      <div className="grid gap-x-10 gap-y-3 @2xl:grid-cols-[minmax(9rem,14rem)_1fr]">
        <div>
          <h2 className="font-semibold">{props.title}</h2>
          {props.hint && <p className="mt-1 text-sm text-soft">{props.hint}</p>}
        </div>
        <div className="min-w-0">{props.children}</div>
      </div>
    </section>
  );
}

export function Row(props: { label: string; detail?: string; children: ReactNode }) {
  return (
    <div className="flex items-baseline justify-between gap-6 pb-4">
      <div className="min-w-0">
        <div>{props.label}</div>
        {props.detail && (
          <div className="text-sm break-words text-soft select-text">{props.detail}</div>
        )}
      </div>
      <div className="shrink-0">{props.children}</div>
    </div>
  );
}

export function TextButton({ open, pressed, ...props }: {
  onClick: () => void;
  disabled?: boolean;
  /** Este botão abre um painel, e ele está aberto? */
  open?: boolean;
  /** Este botão liga e desliga algo, e está ligado? A largura não muda com o texto. */
  pressed?: boolean;
  children: ReactNode;
}) {
  return (
    <button
      type="button"
      {...props}
      aria-expanded={open}
      aria-pressed={pressed}
      className="min-h-6 text-left aria-[pressed]:min-w-16 aria-pressed:font-semibold underline decoration-(--underline) underline-offset-4 hover:decoration-ink disabled:text-soft aria-expanded:decoration-ink aria-expanded:decoration-2"
    />
  );
}

export function ErrorText({ children }: { children: ReactNode }) {
  return (
    <p role="alert" className="pb-4 text-sm text-danger select-text">
      {children}
    </p>
  );
}

/** Um erro com o botão que o resolve ao lado. */
export function Fixable(props: { message: ReactNode; label: string; onFix: () => void; disabled?: boolean }) {
  return (
    <div role="alert" className="flex flex-wrap items-baseline gap-x-5 gap-y-1 pb-4 text-sm">
      <span className="text-danger select-text">{props.message}</span>
      <TextButton onClick={props.onFix} disabled={props.disabled}>
        {props.label}
      </TextButton>
    </div>
  );
}
