import { useCallback, useState } from "react";

/** Roda uma ação, mostra o erro e recarrega a lista. */
export function useAction(reload: () => void) {
  const [failure, setFailure] = useState<string>();
  const [busy, setBusy] = useState(false);
  const run = useCallback(
    (action: Promise<unknown>, then?: () => void) => {
      setFailure(undefined);
      setBusy(true);
      action
        .then(
          () => {
            reload();
            then?.();
          },
          (e) => setFailure(String(e)),
        )
        .finally(() => setBusy(false));
    },
    [reload],
  );
  return { failure, busy, run };
}
