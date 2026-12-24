import { useCallback, useEffect, useRef, useState } from "react";

/**
 * Chama o backend quando `load` muda e ignora respostas atrasadas. O resultado
 * anterior continua na tela enquanto o próximo carrega.
 */
export function useQuery<T>(load: () => Promise<T>) {
  const [state, setState] = useState<{ data?: T; error?: string; loading: boolean }>({
    loading: true,
  });
  const latest = useRef(0);

  const reload = useCallback(() => {
    const id = ++latest.current;
    setState((s) => ({ ...s, loading: true }));
    load().then(
      (data) => id === latest.current && setState({ data, loading: false }),
      (e) => id === latest.current && setState({ error: String(e), loading: false }),
    );
  }, [load]);

  useEffect(() => {
    reload();
    return () => {
      latest.current++;
    };
  }, [reload]);

  return { ...state, reload };
}
