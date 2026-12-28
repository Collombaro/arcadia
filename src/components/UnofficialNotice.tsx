import { t } from "../lib/i18n";

/** O que a pessoa precisa saber antes de conectar uma loja. */
export function UnofficialNotice() {
  return (
    <p className="mt-4 mb-4 max-w-xl text-sm text-soft">
      {t("A Arcádia é um projeto independente, sem vínculo com as lojas. A conexão usa métodos não oficiais, que a loja pode bloquear a qualquer momento e que os termos dela podem não permitir, com risco para a sua conta. O programa é gratuito e fornecido sem garantia. Guarde cópia dos saves que você não pode perder.")}
    </p>
  );
}
