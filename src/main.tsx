// Copyright © 2026 Collombaro. GPL-3.0-or-later, com termos adicionais em TRADEMARKS.md.

import React from "react";
import ReactDOM from "react-dom/client";
import "@fontsource-variable/archivo/wdth.css";
import "./index.css";
import App from "./App";
import { ErrorScreen } from "./components/ErrorScreen";
import { api } from "./lib/api";
import { language, locale } from "./lib/i18n";
import { applyTheme, storedTheme } from "./lib/theme";

document.documentElement.lang = locale;
// Antes do React, para não abrir com as cores de outro tema.
applyTheme(storedTheme());
// O motor do app pede às lojas os textos neste idioma.
void api.setLanguage(language).catch(() => {});

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <ErrorScreen>
      <App />
    </ErrorScreen>
  </React.StrictMode>,
);
