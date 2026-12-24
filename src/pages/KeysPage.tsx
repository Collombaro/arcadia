import { useCallback, useState, type FormEvent } from "react";
import { ErrorText, Page, Section, TextButton } from "../components/Page";
import { api, type GameKey, type NewKey } from "../lib/api";
import { day } from "../lib/format";
import { t } from "../lib/i18n";
import { useAction } from "../lib/useAction";
import { useQuery } from "../lib/useQuery";

const EMPTY: NewKey = { title: "", store: "Steam", origin: "", expires: null, code: "" };

/** As chaves de jogos que a pessoa ainda não usou. */
export function KeysPage() {
  const { data, error, reload } = useQuery(useCallback(() => api.keys(), []));
  const { failure, run } = useAction(reload);
  const [form, setForm] = useState(EMPTY);
  const field = (name: keyof NewKey) => ({
    value: form[name] ?? "",
    onChange: (e: { target: { value: string } }) => setForm({ ...form, [name]: e.target.value }),
  });

  function submit(e: FormEvent) {
    e.preventDefault();
    run(api.addKey(form), () => setForm(EMPTY));
  }

  const waiting = data?.filter((key) => !key.redeemed) ?? [];
  const used = data?.filter((key) => key.redeemed) ?? [];
  const list = (keys: GameKey[]) => (
    <ul>
      {keys.map((key) => (
        <KeyRow key={key.id} item={key} run={run} />
      ))}
    </ul>
  );
  return (
    <Page title={t("Chaves guardadas")}>
      <Section title={t("Guardar uma chave")} hint={t("De bundles, do Prime ou de presente. O código fica no cofre do Windows.")}>
        <form onSubmit={submit} className="grid grid-cols-2 gap-x-6 gap-y-3 pb-2 text-sm">
          <label>
            {t("Jogo")}
            <input {...field("title")} required className="field block w-full" />
          </label>
          <label>
            {t("Chave")}
            <input {...field("code")} required spellCheck={false} className="field block w-full font-mono" />
          </label>
          <label>
            {t("Loja")}
            <input {...field("store")} className="field block w-full" />
          </label>
          <label>
            {t("De onde veio")}
            <input {...field("origin")} placeholder={t("Opcional")} className="field block w-full" />
          </label>
          <label>
            {t("Vence em")}
            <input {...field("expires")} type="date" className="field block w-full" />
          </label>
          <span className="flex items-end">
            <button type="submit" className="primary px-5 py-1.5">
              {t("Guardar")}
            </button>
          </span>
        </form>
        {(failure ?? error) && <ErrorText>{failure ?? error}</ErrorText>}
      </Section>
      <Section title={t("Ainda não usadas")} hint={t("As que vencem primeiro ficam em cima.")}>
        {data && waiting.length === 0 && <p className="text-soft">{t("Nenhuma chave guardada.")}</p>}
        {list(waiting)}
      </Section>
      {used.length > 0 && <Section title={t("Já usadas")}>{list(used)}</Section>}
    </Page>
  );
}

/** "Vence hoje", "Vence em 3 dias". */
function deadline(expires: string): string {
  const [year, month, date] = expires.split("-").map(Number);
  const today = new Date();
  const left = Math.round(
    (Date.UTC(year, month - 1, date) - Date.UTC(today.getFullYear(), today.getMonth(), today.getDate())) / 86_400_000,
  );
  if (left < 0) return t("Venceu em {expires}", { expires: day(expires) });
  if (left === 0) return t("Vence hoje");
  if (left === 1) return t("Vence amanhã");
  return left <= 60 ? t("Vence em {left} dias", { left }) : t("Vence em {expires}", { expires: day(expires) });
}

function KeyRow({ item, run }: { item: GameKey; run: (action: Promise<unknown>, then?: () => void) => void }) {
  const [code, setCode] = useState<string>();
  const [copied, setCopied] = useState(false);
  const [removing, setRemoving] = useState(false);

  async function copy() {
    await navigator.clipboard.writeText(await api.keyCode(item.id));
    setCopied(true);
  }

  return (
    <li className={`border-t border-line py-3 first:border-t-0 first:pt-0 ${item.redeemed ? "text-soft" : ""}`}>
      <div className="flex items-baseline justify-between gap-6">
        <span className="font-medium">{item.title}</span>
        {item.expires && !item.redeemed && (
          <span className={`text-narrow shrink-0 text-sm ${item.expiring || item.expired ? "text-danger" : "text-soft"}`}>
            {deadline(item.expires)}
          </span>
        )}
      </div>
      <div className="text-sm text-soft">{[item.store, item.origin].filter(Boolean).join(", ")}</div>
      {item.owned && !item.redeemed && <p className="text-sm">{t("Você já tem este jogo na biblioteca.")}</p>}
      {item.similar && !item.redeemed && (
        <p className="text-sm">{t("Você tem um parecido: {similar}. Confira antes de usar.", { similar: item.similar })}</p>
      )}
      {code && <p className="py-1 font-mono select-all">{code}</p>}
      <div className="flex flex-wrap gap-x-5 pt-1 text-sm">
        <TextButton onClick={() => run(copy())}>{copied ? t("Copiada") : t("Copiar a chave")}</TextButton>
        {item.redeemable && !item.redeemed && (
          <TextButton onClick={() => run(copy().then(() => api.openRedeemPage(item.store)))}>
            {t("Copiar e abrir a página de resgate")}
          </TextButton>
        )}
        <TextButton onClick={() => (code ? setCode(undefined) : run(api.keyCode(item.id).then(setCode)))}>
          {code ? t("Esconder") : t("Mostrar")}
        </TextButton>
        <TextButton onClick={() => run(api.setKeyRedeemed(item.id, !item.redeemed))}>
          {item.redeemed ? t("Não foi usada") : t("Já usei")}
        </TextButton>
        {removing ? (
          <>
            <TextButton onClick={() => run(api.deleteKey(item.id))}>{t("Apagar de vez")}</TextButton>
            <TextButton onClick={() => setRemoving(false)}>{t("Não apagar")}</TextButton>
          </>
        ) : (
          <TextButton onClick={() => setRemoving(true)}>{t("Apagar")}</TextButton>
        )}
      </div>
    </li>
  );
}
