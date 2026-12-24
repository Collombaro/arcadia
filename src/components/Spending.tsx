import { useCallback, useState, type FormEvent } from "react";
import { api, type Spending as Spent } from "../lib/api";
import { cents, day, LOCAL_CURRENCY, money } from "../lib/format";
import { locale, t } from "../lib/i18n";
import { tell } from "../lib/notice";
import { useAction } from "../lib/useAction";
import { useQuery } from "../lib/useQuery";
import { Dropdown } from "./Dropdown";
import { ErrorText, Section, TextButton } from "./Page";

type Purchase = Spent["purchases"][number];

const names = new Intl.DisplayNames(locale, { type: "currency" });
const CURRENCIES = ["BRL", "USD", "EUR", "GBP", "ARS", "CLP", "COP", "MXN", "PEN", "UYU"].map((code) => ({
  value: code,
  label: `${code}, ${names.of(code)}`,
}));

/** "Steam R$ 10,00, GOG R$ 5,00". */
function byStore(purchases: Purchase[], currency: string): string {
  const totals = new Map<string, number>();
  for (const { store, cents } of purchases) {
    const name = store || t("sem loja");
    totals.set(name, (totals.get(name) ?? 0) + cents);
  }
  return [...totals].map(([store, cents]) => `${store} ${money(cents, currency)}`).join(", ");
}

interface Props {
  /** Vazio: a moeda do idioma. */
  currency: string;
  onCurrency: (currency: string) => void;
}

export function Spending({ currency: chosen, onCurrency }: Props) {
  const currency = chosen || LOCAL_CURRENCY;
  const { data, error, reload } = useQuery(useCallback(() => api.spending(), []));
  const { failure, run } = useAction(reload);
  const [title, setTitle] = useState("");
  const [value, setValue] = useState("");
  const [store, setStore] = useState("");
  const [bought, setBought] = useState("");
  const understood = cents(value);

  function submit(e: FormEvent) {
    e.preventDefault();
    if (understood === null || !title.trim()) return;
    run(api.addPurchase(title, store, understood, bought || null), () => {
      setTitle("");
      setValue("");
    });
  }

  const remove = (p: Purchase) =>
    run(api.deletePurchase(p.id), () =>
      tell({
        message: t("{title}, {valor}: apagado dos gastos.", { title: p.title, valor: money(p.cents, currency) }),
        undo: () => api.addPurchase(p.title, p.store, p.cents, p.bought).then(reload),
      }),
    );

  return (
    <Section
      title={t("Gastos")}
      hint={t("Anotados por você: as lojas não informam o que foi pago. O custo por hora usa o tempo jogado.")}
    >
      {(failure ?? error) && <ErrorText>{failure ?? error}</ErrorText>}
      <form onSubmit={submit} className="grid grid-cols-2 gap-x-5 gap-y-3 pb-4 text-sm">
        <label>
          {t("Jogo")}
          <input value={title} onChange={(e) => setTitle(e.target.value)} className="field block w-full" />
        </label>
        <label>
          {t("Valor")}
          <input
            value={value}
            onChange={(e) => setValue(e.target.value)}
            placeholder={money(5990, currency)}
            inputMode="decimal"
            aria-describedby="valor-entendido"
            className="field block w-full"
          />
          <span id="valor-entendido" role="status" className="block h-5 text-narrow">
            {value.trim() &&
              (understood === null ? (
                <span className="text-danger">{t("Não entendi este valor.")}</span>
              ) : (
                <span className="text-soft">{t("Vai guardar {valor}", { valor: money(understood, currency) })}</span>
              ))}
          </span>
        </label>
        <label>
          {t("Loja")}
          <input value={store} onChange={(e) => setStore(e.target.value)} placeholder={t("Opcional")} className="field block w-full" />
        </label>
        <label>
          {t("Data da compra")}
          <input value={bought} onChange={(e) => setBought(e.target.value)} type="date" className="field block w-full" />
        </label>
        <div className="col-span-2 flex items-center justify-between gap-5">
          <button type="submit" disabled={understood === null || !title.trim()} className="primary px-5 py-1.5">
            {t("Anotar")}
          </button>
          <Dropdown right label={t("Moeda")} value={currency} options={CURRENCIES} onChange={onCurrency} />
        </div>
      </form>
      {data && data.purchases.length > 0 && (
        <p className="pb-2">
          {t("Total: {totalCents}", { totalCents: money(data.totalCents, currency) })}
          <span className="text-soft"> ({byStore(data.purchases, currency)})</span>
        </p>
      )}
      <ul className="text-narrow text-sm">
        {data?.purchases.map((p) => (
          <li key={p.id} className="flex justify-between gap-6 border-t border-line py-1">
            <span>
              {p.title}
              <span className="text-soft">
                {p.store && `, ${p.store}`}
                {p.bought && `, ${day(p.bought)}`}
              </span>
            </span>
            <span className="flex shrink-0 gap-4">
              <span>
                {money(p.cents, currency)}
                {p.centsPerHour !== null && (
                  <span className="text-soft">{t(", {centsPerHour} por hora", { centsPerHour: money(p.centsPerHour, currency) })}</span>
                )}
              </span>
              <TextButton onClick={() => remove(p)}>{t("Apagar")}</TextButton>
            </span>
          </li>
        ))}
      </ul>
    </Section>
  );
}
