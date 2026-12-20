import type { Provenance } from "@sentinel/shared-types";

const LABEL: Record<Provenance, string> = { mock: "Mock data", simulated: "Simulated", real: "Real data" };

/** Labels where data came from. "real" is never styled as verified protection (emerald). */
export function ProvenanceBadge({ provenance }: { provenance: Provenance }) {
  const tone = provenance === "real" ? "badge badge-real" : "badge badge-mock";
  // role="img" because aria-label is prohibited on a bare span.
  return (
    <span className={tone} role="img" aria-label={`Data provenance: ${provenance}`}>
      {LABEL[provenance]}
    </span>
  );
}
