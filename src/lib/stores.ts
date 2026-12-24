import type { Store } from "./api";
import { t } from "./i18n";

export const STORE_NAME: Record<Store, string> = {
  steam: "Steam",
  gog: "GOG",
  epic: "Epic",
  amazon: "Amazon",
  itch: "itch.io",
  manual: t("Avulsos"),
};
