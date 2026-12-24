import { useCallback, useEffect, useState } from "react";
import { BarChart } from "../components/BarChart";
import { Art } from "../components/Art";
import { ErrorText, Page, Section, TextButton } from "../components/Page";
import { api, type Period, type Recap } from "../lib/api";
import { day, playtime } from "../lib/format";
import { STORE_NAME } from "../lib/stores";
import { useQuery } from "../lib/useQuery";
import { Spending } from "../components/Spending";
import { locale, t } from "../lib/i18n";

const PERIODS: [Period, string][] = [
  ["week", t("Semana")],
  ["month", t("Mês")],
  ["year", t("Ano")],
];
/** Frases inteiras, para cada idioma montar a sua: igual, a mais e a menos. */
const COMPARED: Record<Period, [string, string, string]> = {
  week: [
    t("O mesmo tempo da semana anterior."),
    t("{time} a mais que na semana anterior."),
    t("{time} a menos que na semana anterior."),
  ],
  month: [
    t("O mesmo tempo do mês anterior."),
    t("{time} a mais que no mês anterior."),
    t("{time} a menos que no mês anterior."),
  ],
  year: [
    t("O mesmo tempo do ano anterior."),
    t("{time} a mais que no ano anterior."),
    t("{time} a menos que no ano anterior."),
  ],
};
const monthName = new Intl.DateTimeFormat(locale, { month: "short", timeZone: "UTC" });
const MONTHS = Array.from({ length: 12 }, (_, i) => monthName.format(new Date(Date.UTC(2026, i, 1))).replace(".", ""));

interface Props {
  revision: number;
  onOpen: (game: number) => void;
  currency: string;
  onCurrency: (currency: string) => void;
}

export function StatsPage({ revision, onOpen, currency, onCurrency }: Props) {
  const [period, setPeriod] = useState<Period>("month");
  const [back, setBack] = useState(0);
  const load = useCallback(() => api.recap(period, back), [period, back, revision]);
  const { data, error } = useQuery(load);
  return (
    <Page wide title={t("Estatísticas")}>
      <div className="mt-6 flex flex-wrap items-baseline gap-x-6">
        {PERIODS.map(([value, label]) => (
          <button
            key={value}
            type="button"
            aria-pressed={period === value}
            onClick={() => {
              setPeriod(value);
              setBack(0);
            }}
            className={`border-b-2 ${period === value ? "border-ink" : "border-transparent text-soft hover:text-ink"}`}
          >
            {label}
          </button>
        ))}
        <span className="ml-auto flex items-baseline gap-5">
          <TextButton
            disabled={!data?.firstDay || data.from <= data.firstDay}
            onClick={() => setBack(back + 1)}
          >
            {t("Anterior")}
          </TextButton>
          {data && (
            <span className="text-narrow">
              {t("{from} a {to}", { from: day(data.from), to: day(data.to) })}
            </span>
          )}
          <TextButton disabled={back === 0} onClick={() => setBack(back - 1)}>
            {t("Seguinte")}
          </TextButton>
        </span>
      </div>
      {error && <ErrorText>{error}</ErrorText>}
      <div className="grid items-start gap-x-12 xl:grid-cols-2">
        <div className="min-w-0">{data && <RecapSections recap={data} period={period} onOpen={onOpen} />}</div>
        <div className="min-w-0">
          <Achievements revision={revision} onOpen={onOpen} />
          <Spending currency={currency} onCurrency={onCurrency} />
        </div>
      </div>
    </Page>
  );
}

function difference(recap: Recap, period: Period): string | null {
  if (!recap.previousMinutes) return null;
  const [same, more, less] = COMPARED[period];
  const delta = recap.minutes - recap.previousMinutes;
  if (Math.abs(delta) < 1) return same;
  return (delta > 0 ? more : less).replace("{time}", playtime(Math.abs(delta)));
}

interface SectionsProps {
  recap: Recap;
  period: Period;
  onOpen: (game: number) => void;
}

function RecapSections({ recap, period, onOpen }: SectionsProps) {
  const count = (n: number, one: string, many: string) => `${n} ${n === 1 ? one : many}`;
  const compared = difference(recap, period);
  const bars = recap.buckets.map(([key, minutes]) => ({
    key,
    value: minutes,
    label: period === "year" ? MONTHS[Number(key.slice(5, 7)) - 1] : key.slice(8, 10),
    title: `${period === "year" ? `${MONTHS[Number(key.slice(5, 7)) - 1]} ${key.slice(0, 4)}` : day(key)}: ${playtime(minutes)}`,
  }));
  return (
    <>
      <Section title={t("Jogado pela Arcádia")} hint={t("O que ela mediu neste PC, no período escolhido.")}>
        <p className="title-wide text-4xl">{playtime(recap.minutes)}</p>
        {compared && <p className="text-soft">{compared}</p>}
        <p className="text-narrow mt-1">
          {[
            count(recap.gamesPlayed, t("jogo"), t("jogos")),
            count(recap.newGames, t("novo"), t("novos")),
            count(recap.sessions, t("sessão"), t("sessões")),
            count(recap.daysPlayed, t("dia jogado"), t("dias jogados")),
            count(recap.achievements, t("conquista"), t("conquistas")),
          ].join(", ")}
        </p>
        {recap.longest && (
          <p className="text-narrow text-soft">
            {t("Maior sessão: {minutes} de {title}, em {day}.", { minutes: playtime(recap.longest.minutes), title: recap.longest.title, day: day(recap.longest.day) })}
          </p>
        )}
        {recap.minutes > 0 && <BarChart bars={bars} format={playtime} />}
      </Section>
      {recap.storeMinutes > 0 && (
        <Section title={t("Contado pelas lojas")} hint={t("De todos os tempos e sem data: não entra na conta do período.")}>
          <p className="title-wide text-2xl">{playtime(recap.storeMinutes)}</p>
        </Section>
      )}
      {recap.top.length > 0 && (
        <Section title={t("Mais jogados")}>
          <ol className="text-narrow">
            {recap.top.map((game) => (
              <li key={game.groupId} className="flex items-center gap-4 border-t border-line py-2">
                <Art url={game.coverUrl} size="cover" title="" className="h-14 w-10 shrink-0" />
                <span className="min-w-0 flex-1 truncate">
                  <TextButton onClick={() => onOpen(game.groupId)}>{game.title}</TextButton>
                  {game.new && <span className="text-soft"> {" "}{t("novo")}</span>}
                </span>
                <span className="shrink-0">{playtime(game.minutes)}</span>
              </li>
            ))}
          </ol>
          {recap.stores.length > 1 && (
            <p className="text-narrow pt-2 text-soft">
              {t("Por loja: {valor}", { valor: recap.stores.map(([store, m]) => `${STORE_NAME[store]} ${playtime(m)}`).join(", ") })}
            </p>
          )}
        </Section>
      )}
    </>
  );
}

function Achievements({ revision, onOpen }: { revision: number; onOpen: (game: number) => void }) {
  const overview = useQuery(useCallback(() => api.achievementsOverview(), [revision]));
  const progress = useQuery(useCallback(() => api.achievementsProgress(), [revision]));
  const [error, setError] = useState<string>();
  const running = progress.data?.running ?? false;
  const { reload } = progress;
  // O fim da atualização também chega por aqui, mesmo sem mudança na biblioteca.
  useEffect(() => {
    if (!running) return;
    const timer = setInterval(reload, 2000);
    return () => clearInterval(timer);
  }, [running, reload]);
  const data = overview.data;

  return (
    <Section title={t("Conquistas")} hint={t("Steam, GOG e Epic. Um jogo repetido conta uma vez.")}>
      {(error ?? overview.error) && <ErrorText>{error ?? overview.error}</ErrorText>}
      <p className="pb-2">
        <TextButton
          disabled={running}
          onClick={() =>
            void api.refreshAllAchievements().then(reload, (e) => setError(String(e)))
          }
        >
          {running ? t("Consultando as lojas") : t("Atualizar dos jogos que você abriu")}
        </TextButton>
        {progress.data && progress.data.total > 0 && (
          <span className="pl-4 text-soft">
            {t("{done} de {total}", { done: progress.data.done, total: progress.data.total })}
            {progress.data.failed > 0 && t(", {failed} sem resposta", { failed: progress.data.failed })}
          </span>
        )}
      </p>
      {data && data.total === 0 && <p className="text-soft">{t("Nenhuma conquista consultada ainda.")}</p>}
      {data && data.total > 0 && (
        <>
          <p>
            {t("{unlocked} de {total} conseguidas", { unlocked: data.unlocked, total: data.total })}
            {data.complete > 0 && t(", {complete} {valor}", { complete: data.complete, valor: data.complete === 1 ? t("jogo completo") : t("jogos completos") })}
          </p>
          <div className="grid grid-cols-2 gap-x-8 pt-3 text-sm text-narrow">
            <div>
              <h3 className="font-semibold">{t("Últimas")}</h3>
              <ul>
                {data.recent.map((item) => (
                  <li key={`${item.game}-${item.name}`} className="border-t border-line py-1">
                    {item.name}
                    <span className="block text-soft">
                      {item.game}, {day(item.unlockedAt)}
                    </span>
                  </li>
                ))}
              </ul>
            </div>
            <div>
              <h3 className="font-semibold">{t("Mais perto de completar")}</h3>
              <ul>
                {data.closest.map((game) => (
                  <li key={game.groupId} className="flex justify-between gap-4 border-t border-line py-1">
                    <span className="truncate">
                      <TextButton onClick={() => onOpen(game.groupId)}>{game.title}</TextButton>
                    </span>
                    <span className="shrink-0 text-soft">
                      {t("{unlocked} de {total}", { unlocked: game.unlocked, total: game.total })}
                    </span>
                  </li>
                ))}
              </ul>
            </div>
          </div>
        </>
      )}
    </Section>
  );
}
