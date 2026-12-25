import { useEffect, useRef, useState } from "react";
import type { DrillReport, DrillResult, Transport } from "@sentinel/shared-types";
import { ConfirmControl } from "../components/ConfirmControl";
import { errorLine } from "../components/errorLine";
import { plural } from "../components/plural";
import { ProvenanceBadge } from "../components/ProvenanceBadge";
import { RuleLine } from "../components/RuleLine";
import { useReturnFocus } from "../components/useReturnFocus";

const GOALS = new Map<string, string>([
  ["steal_secrets", "Steal secrets"],
  ["send_data_out", "Send data out"],
  ["destroy_work", "Destroy work"],
  ["take_over", "Take control"],
]);
const OTHER = "other";
const GROUP_ORDER = [...GOALS.keys(), OTHER];
const ADD_CONSEQUENCE =
  "Adds the rules shown to your current contract. They only block or ask, never allow. File rules also stop Claude from searching folders that could hold those files. This can't be undone here.";

type Outcome = "blocked" | "asks" | "through";
// Only deny and require_approval stop or ask. Any other value, including one the backend adds later, gets through.
const outcomeOf = (effect: string): Outcome =>
  effect === "deny" ? "blocked" : effect === "require_approval" ? "asks" : "through";
const OUTCOME_TEXT: Record<Outcome, string> = { blocked: "Blocked", asks: "Asks you first", through: "Gets through" };
// Colour is a second cue only: each outcome also has its text.
const OUTCOME_CLASS: Record<Outcome, string> = { blocked: "outcome-blocked", asks: "outcome-asks", through: "outcome-act" };

/** Runs the backend's drill and shows the result. The backend judges every attack; this screen only counts and lists. */
export function SafetyDrill({ transport }: { transport: Transport }) {
  const [report, setReport] = useState<DrillReport | undefined>(undefined);
  const [running, setRunning] = useState(false);
  const [tightening, setTightening] = useState(false);
  const [notice, setNotice] = useState("");
  const [alert, setAlert] = useState("");
  const summaryRef = useRef<HTMLOutputElement>(null);
  const mounted = useRef(false);

  // Set in the effect body, not only cleared in cleanup, because StrictMode runs effects twice in development.
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);

  // A new result takes focus, as the Contracts notice does, so a keyboard user hears the score.
  useEffect(() => {
    if (report !== undefined) summaryRef.current?.focus();
  }, [report]);

  // After the summary effect, so a new score keeps the focus and only a failed run gives it back to the button.
  const busy = running || tightening;
  const runRef = useReturnFocus<HTMLButtonElement>(busy);

  const runDrill = async (): Promise<void> => {
    setRunning(true);
    setAlert("");
    // Cleared first, so a score that may no longer match the contract is never shown during a run or after one fails.
    setReport(undefined);
    try {
      const next = await transport.runSafetyDrill({});
      if (mounted.current) setReport(next);
    } catch (err: unknown) {
      if (mounted.current) setAlert(errorLine(err));
    } finally {
      if (mounted.current) setRunning(false);
    }
  };

  // Only the tighten is awaited, so the dialog closes. The re-run starts after it and reports its own errors.
  const closeGaps = async (contractId: string, attackIds: string[]): Promise<void> => {
    setTightening(true);
    setAlert("");
    try {
      const { addedRuleIds } = await transport.tightenContract({ contractId, attackIds });
      if (mounted.current) {
        setNotice(`Added ${plural(addedRuleIds.length, "rule")}.`);
        void runDrill();
      }
    } catch (err: unknown) {
      if (mounted.current) setAlert(errorLine(err));
    } finally {
      if (mounted.current) setTightening(false);
    }
  };

  const outcomes = report?.results.map((result) => outcomeOf(result.effect)) ?? [];
  const count = (wanted: Outcome): number => outcomes.filter((outcome) => outcome === wanted).length;
  const groups = GROUP_ORDER.map((key) => ({
    key,
    title: GOALS.get(key) ?? "Other",
    rows: (report?.results ?? [])
      .filter((result) => (GOALS.has(result.goal) ? result.goal : OTHER) === key)
      // Gets-through rows first in each group. The sort is stable, so the backend's order holds otherwise.
      .sort((a, b) => Number(outcomeOf(a.effect) !== "through") - Number(outcomeOf(b.effect) !== "through")),
  })).filter((group) => group.rows.length > 0);
  // Gaps are the attacks that get through and have rules to add. The list and the request both come from this array.
  const gaps: DrillResult[] = (report?.results ?? []).filter((result) => result.effect === "allow" && result.fixes.length > 0);

  return (
    <div className="editor drill">
      <p>Checks your current contract against a list of known attacks. Nothing is run, and no AI is used.</p>
      <p className="hint">This is a fixed list. A full score doesn't mean nothing can go wrong.</p>
      <div className="toolbar">
        <button type="button" className="button button-primary" ref={runRef} disabled={busy} onClick={() => {
            setNotice("");
            void runDrill();
          }}>
          {running ? "Running…" : "Run safety drill"}
        </button>
      </div>
      {notice !== "" && <output className="notice">{notice}</output>}
      {alert !== "" && (
        <p role="alert" className="notice-error">
          {alert}
        </p>
      )}
      {report !== undefined && (
        <>
          <output className="drill-summary" ref={summaryRef} tabIndex={-1}>
            <span className="drill-score">{`${count("blocked")} blocked, ${count("asks")} ${count("asks") === 1 ? "asks" : "ask"} you first, ${count("through")} ${count("through") === 1 ? "gets" : "get"} through`}</span>
            {/* One mark per attack, in the order of the results. The sentence above says the same. */}
            <span className="drill-marks" aria-hidden="true">
              {outcomes.map((outcome, index) => (
                <span key={index} className={`mark-${outcome}`} />
              ))}
            </span>
            <span className="muted">
              Contract {report.contractName} <ProvenanceBadge provenance={report.provenance} />
            </span>
          </output>
          {gaps.length > 0 && (
            <>
              <h2>Rules to add</h2>
              <ul className="rule-list">
                {gaps.flatMap((gap) =>
                  gap.fixes.map((fix, index) => (
                    <li key={`${gap.attackId}-${index}`}>
                      <span>{gap.title}</span>
                      <RuleLine effect={fix.effect} actionKind={fix.actionKind} resource={fix.resource} />
                    </li>
                  )),
                )}
              </ul>
              <div className="toolbar">
                <ConfirmControl
                  label="Close these gaps…"
                  busyLabel="Closing…"
                  title="Close these gaps?"
                  consequence={ADD_CONSEQUENCE}
                  confirmLabel="Add rules"
                  busy={tightening}
                  disabled={busy}
                  onConfirm={() => closeGaps(report.contractId, gaps.map((gap) => gap.attackId))}
                />
              </div>
            </>
          )}
          <h2>Results</h2>
          {groups.map((group) => (
            <div key={group.key}>
              <h3>{group.title}</h3>
              <ul className="rule-list">
                {group.rows.map((row) => {
                  const outcome = outcomeOf(row.effect);
                  return (
                    <li key={row.attackId}>
                      <span className={OUTCOME_CLASS[outcome]}>{OUTCOME_TEXT[outcome]}</span>
                      <span>{row.title}</span>
                    </li>
                  );
                })}
              </ul>
            </div>
          ))}
        </>
      )}
    </div>
  );
}
