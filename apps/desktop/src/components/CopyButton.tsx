import { useEffect, useState } from "react";
import { Icon } from "./Icon";

const RESULT_MS = 2000;

/** Copies one value the screen already shows. `what` names it, for example "session id". */
export function CopyButton({ value, what }: { value: string; what: string }) {
  const [result, setResult] = useState<"" | "Copied" | "Copy failed">("");

  useEffect(() => {
    if (result === "") return;
    const id = setTimeout(() => setResult(""), RESULT_MS);
    return () => clearTimeout(id);
  }, [result]);

  const copy = async (): Promise<void> => {
    try {
      await navigator.clipboard.writeText(value);
      setResult("Copied");
    } catch {
      setResult("Copy failed");
    }
  };

  return (
    <span className="copy">
      <button type="button" className="icon-button" aria-label={`Copy ${what} ${value}`} onClick={() => void copy()}>
        <Icon name={result === "Copied" ? "check" : result === "Copy failed" ? "cross" : "copy"} />
      </button>
      <span aria-live="polite" className="copy-result">
        {result}
      </span>
    </span>
  );
}
