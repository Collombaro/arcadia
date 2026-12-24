import { useCallback, useState } from "react";
import { CandidateLine } from "../components/CandidateLine";
import { ErrorText, Page, Section, TextButton } from "../components/Page";
import { api, type Candidate } from "../lib/api";
import { storeNames } from "../lib/format";
import { useQuery } from "../lib/useQuery";
import { t } from "../lib/i18n";
import { tell } from "../lib/notice";

interface Props {
  /** Muda quando a biblioteca muda no banco. */
  revision: number;
  onOpen: (game: number) => void;
}

export function DuplicatesPage({ revision, onOpen }: Props) {
  // `revision` só força uma nova leitura.
  const load = useCallback(() => api.review(), [revision]);
  const { data, error } = useQuery(load);
  const [failure, setFailure] = useState<string>();

  function run(action: Promise<unknown>) {
    setFailure(undefined);
    action.catch((e) => setFailure(String(e)));
  }

  async function join(a: Candidate, b: Candidate) {
    await api.joinGames(a.id, b.id);
    tell({
      message: t("{outro} agora é uma versão de {title}.", { outro: b.title, title: a.title }),
      undo: () => api.splitVersion(b.id),
    });
  }

  const problem = failure ?? error;
  return (
    <Page title={t("Duplicados")}>
      {problem && <ErrorText>{problem}</ErrorText>}
      {data && data.suggestions.length > 0 && (
        <Section
          title={t("Para revisar ({length})", { length: data.suggestions.length })}
          hint={t("Os nomes são parecidos, mas podem ser jogos diferentes. Dá para mudar depois, na tela do jogo.")}
        >
          {data.suggestions.map(([a, b]) => (
            <div key={`${a.id}-${b.id}`} className="flex items-center justify-between gap-6 pb-5">
              <div className="min-w-0">
                <CandidateLine item={a} onOpen={onOpen} />
                <CandidateLine item={b} onOpen={onOpen} />
              </div>
              <div className="flex shrink-0 gap-5">
                <TextButton onClick={() => run(join(a, b))}>{t("É o mesmo jogo")}</TextButton>
                <TextButton onClick={() => run(api.keepApart(a.id, b.id))}>{t("São diferentes")}</TextButton>
              </div>
            </div>
          ))}
        </Section>
      )}
      {data && (
        <Section
          title={t("Em mais de uma loja ({length})", { length: data.duplicates.length })}
          hint={t("A mesma edição, comprada ou resgatada mais de uma vez.")}
        >
          {data.duplicates.length === 0 && <p className="text-soft">{t("Nenhum jogo repetido.")}</p>}
          <ul>
            {data.duplicates.map((item) => (
              <li key={`${item.groupId}-${item.title}`}>
                <button
                  type="button"
                  onClick={() => onOpen(item.groupId)}
                  className="group text-narrow flex w-full items-baseline justify-between gap-6 py-1 text-left"
                >
                  <span className="truncate font-medium group-hover:underline">{item.title}</span>
                  <span className="shrink-0 text-sm text-soft">{storeNames(item.stores)}</span>
                </button>
              </li>
            ))}
          </ul>
        </Section>
      )}
    </Page>
  );
}
