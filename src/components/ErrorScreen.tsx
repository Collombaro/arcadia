import { Component, type ReactNode } from "react";
import { api } from "../lib/api";
import { t } from "../lib/i18n";

/** Um erro na tela não pode deixar a janela vazia: mostra o que houve e anota. */
export class ErrorScreen extends Component<{ children: ReactNode }, { message?: string }> {
  state: { message?: string } = {};

  static getDerivedStateFromError(error: unknown) {
    return { message: String(error) };
  }

  componentDidCatch(error: unknown) {
    void api.logError(String(error));
  }

  render() {
    if (!this.state.message) return this.props.children;
    return (
      <div className="px-8 pt-8">
        <h1 className="title-wide text-3xl">{t("Algo deu errado")}</h1>
        <p className="py-4 select-text">{this.state.message}</p>
        <button type="button" className="underline underline-offset-4" onClick={() => location.reload()}>
          {t("Recarregar")}
        </button>
      </div>
    );
  }
}
