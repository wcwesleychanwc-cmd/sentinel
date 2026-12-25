import { useEffect, useState } from "react";
import type { SecurityContract, SecurityEvent, Transport } from "@sentinel/shared-types";
import { decisionOf } from "./decisionOf";
import { errorLine } from "./errorLine";
import { Icon } from "./Icon";
import { plural } from "./plural";
import { ProvenanceBadge } from "./ProvenanceBadge";
import { Time } from "./Time";

export const ACTIVITY_POLL_MS = 5000;
const SHOWN = 8;
// The backend's largest page (INTERFACES.md), so the counts cover as much as one request can.
const LIMIT = 200;

type Kind = "deny" | "allow" | "approved";
// Neutral sits between red and amber, so the two are never side by side in the bar.
const KINDS: { effect: Kind; label: string }[] = [
  { effect: "deny", label: "Blocked" },
  { effect: "allow", label: "Allowed" },
  { effect: "approved", label: "Approved by you" },
];

/**
 * The log holds only final decisions: an action you approved is an `allow` with an approval id, and one you denied or
 * let expire is a `deny`. Any other effect counts as blocked, the same way DecisionDetail reads it.
 */
const effectOf = (event: SecurityEvent): Kind | undefined => {
  const decision = decisionOf(event);
  if (decision === undefined) return undefined;
  if (decision.effect !== "allow") return "deny";
  return decision.approvalId === undefined ? "allow" : "approved";
};

// `contracts` is the error text when only the contracts could not be read: the log is still worth showing.
type Loaded = { events: SecurityEvent[]; more: boolean; contracts: SecurityContract[] | string };

/** Counts and lists the audit log's newest page, and names the active contract. Reads only. */
export function Activity({ transport }: { transport: Transport }) {
  const [loaded, setLoaded] = useState<Loaded | undefined>(undefined);
  const [error, setError] = useState("");
  const [paused, setPaused] = useState(false);

  useEffect(() => {
    if (paused) return;
    let active = true;
    let busy = false;
    const check = async (): Promise<void> => {
      if (busy) return;
      busy = true;
      try {
        const [page, contracts] = await Promise.all([
          transport.getAuditHistory({ limit: LIMIT }),
          transport.listContracts({ status: "active" }).catch(errorLine),
        ]);
        if (!active) return;
        setLoaded({ events: page.items, more: page.nextCursor !== null, contracts });
        setError("");
      } catch (err: unknown) {
        if (active) setError(errorLine(err));
      } finally {
        busy = false;
      }
    };
    void check();
    const id = setInterval(() => void check(), ACTIVITY_POLL_MS);
    return () => {
      active = false;
      clearInterval(id);
    };
  }, [transport, paused]);

  // Not an alert: this repeats every few seconds, and the text under it says the numbers are old.
  const errorText = error === "" ? null : <p className="notice-error">{error}</p>;
  if (loaded === undefined) return errorText ?? <p>Loading…</p>;

  const effects = loaded.events.map(effectOf).filter((effect) => effect !== undefined);
  const counts = KINDS.map((kind) => ({ ...kind, count: effects.filter((effect) => effect === kind.effect).length }));

  // Every kind of data behind the counts is named, so mock or simulated numbers never pass for real ones.
  const sources = [...new Set(loaded.events.map((event) => event.provenance))];

  return (
    <>
      {errorText}
      {error !== "" && <p className="muted">Showing the last numbers that could be read.</p>}
      <section className="card" aria-labelledby="decisions-heading">
        <div className="section-head">
          <h2 id="decisions-heading">Decisions</h2>
          <span className="row">
            {sources.map((provenance) => (
              <ProvenanceBadge key={provenance} provenance={provenance} />
            ))}
          </span>
        </div>
        <dl className="figures">
          {counts.map(({ effect, label, count }) => (
            <div key={effect}>
              <dt>
                <span className={`swatch mark-${effect}`} aria-hidden="true" />
                {label}
              </dt>
              <dd>{count}</dd>
            </div>
          ))}
        </dl>
        {effects.length > 0 && (
          <div className="split-bar" aria-hidden="true">
            {counts
              .filter(({ count }) => count > 0)
              .map(({ effect, label, count }) => (
                <span key={effect} className={`mark-${effect}`} style={{ flexGrow: count }} title={`${label}: ${count}`} />
              ))}
          </div>
        )}
        <p className="hint">
          {loaded.more
            ? `Counted from the newest ${plural(loaded.events.length, "event")}. Older ones are on Evidence.`
            : `Counted from all ${plural(loaded.events.length, "event")} in the audit log.`}
        </p>
      </section>
      <section className="card" aria-labelledby="active-heading">
        <h2 id="active-heading">Active contract</h2>
        {typeof loaded.contracts === "string" ? (
          <p className="notice-error">{loaded.contracts}</p>
        ) : loaded.contracts.length === 0 ? (
          <p>None. Without one, every action is denied.</p>
        ) : (
          <ul className="plain-list">
            {loaded.contracts.map((contract) => (
              <li key={contract.id} className="row">
                <span className="strong">{contract.name}</span>
                <span className="muted">{plural(contract.rules.filter((rule) => rule.enabled).length, "rule")} in use</span>
                <ProvenanceBadge provenance={contract.provenance} />
              </li>
            ))}
          </ul>
        )}
      </section>
      <section className="status-wide" aria-labelledby="activity-heading">
        <div className="section-head">
          <h2 id="activity-heading">Recent activity</h2>
          <button type="button" className="button button-quiet" onClick={() => setPaused((value) => !value)}>
            {paused ? "Resume updates" : "Pause updates"}
          </button>
        </div>
        {loaded.events.length === 0 ? (
          <p>No events recorded.</p>
        ) : (
          <ul className="feed">
            {loaded.events.slice(0, SHOWN).map((event) => (
              <li key={event.id}>
                <span className={`feed-severity severity-${event.severity}`}>
                  <Icon name={event.severity === "error" ? "cross" : event.severity === "warning" ? "alert" : "info"} />
                  {event.severity}
                </span>
                <span>{event.message}</span>
                <ProvenanceBadge provenance={event.provenance} />
                <Time value={event.occurredAt} />
              </li>
            ))}
          </ul>
        )}
      </section>
    </>
  );
}
