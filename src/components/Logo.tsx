/** O nome do app, com o símbolo no lugar do A. A forma é a de `assets/icon-small.svg`. */
export function Logo({ className = "" }: { className?: string }) {
  return (
    <span role="img" aria-label="Arcádia" className={`title-wide flex items-baseline gap-[0.03em] ${className}`}>
      {/* A altura é a das maiúsculas da Archivo. */}
      <svg aria-hidden="true" viewBox="12 20 232 216" className="h-[0.686em] shrink-0">
        <path fill="currentColor" d="M12 236 82 20h92l70 216z" />
        <path fill="#a83a1c" d="M66 236v-96a62 62 0 0 1 124 0v96z" />
        <path fill="#ff6a3d" d="M94 236v-72a34 34 0 0 1 68 0v72z" />
      </svg>
      <span aria-hidden="true">rcádia</span>
    </span>
  );
}
