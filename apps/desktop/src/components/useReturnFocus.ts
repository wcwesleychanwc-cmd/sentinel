import { useEffect, useRef, type RefObject } from "react";

/** A button disabled while its own work runs drops focus to the page. This gives it back when the work ends, unless focus moved on. */
export function useReturnFocus<T extends HTMLElement>(busy: boolean): RefObject<T | null> {
  const ref = useRef<T>(null);
  const wasBusy = useRef(false);
  useEffect(() => {
    if (wasBusy.current && !busy && document.activeElement === document.body) ref.current?.focus();
    wasBusy.current = busy;
  }, [busy]);
  return ref;
}
