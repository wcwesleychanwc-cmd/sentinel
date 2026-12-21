import type { Provenance } from "@sentinel/shared-types";

const LABEL: Record<Provenance, string> = { mock: "Mock data", simulated: "Simulated", real: "Real data" };

/** Labels where data came from. "real" is never styled as verified protection (emerald). */
export function ProvenanceBadge({ provenance }: { provenance: Provenance }) {
  const tone = provenance === "real" ? "badge badge-real" : "badge badge-mock";
  // The visible text is the accessible name; it is never colour alone.
  return <span className={tone}>{LABEL[provenance]}</span>;
}
