import { useEffect, useState } from "react";
import type { AppStatus, Transport } from "@sentinel/shared-types";
import { Activity } from "../components/Activity";
import { Icon } from "../components/Icon";

const UNVERIFIED_NOTE = "SENTINEL asks you before risky actions. Nothing here is verified protection yet.";
const VERIFIED_NOTE =
  "SENTINEL asks you before risky actions. In a session you start here, your computer also limits the files and sites Claude can reach.";
const NEXT = "The Safety drill checks an existing contract against known attacks without running them.";

/** Shows the backend's status as it reports it. A capability reads as verified only when the backend says so. */
export function Status({
  status,
  waiting,
  transport,
  onNavigate,
  hasFolder,
  simulated,
}: {
  status: AppStatus;
  waiting: number | undefined;
  /** Without it, only the backend's own status is shown. */
  transport?: Transport;
  onNavigate?: (section: "Sessions" | "Contracts" | "Safety drill" | "Live Lens") => void;
  hasFolder?: boolean;
  simulated?: boolean;
}) {
  // Only real data can say this, and only for a limit the backend reports as both enforced and verified.
  const verified =
    status.provenance === "real" && status.enforcement.capabilities.some((c) => c.verified && c.status === "enforced");
  const [step, setStep] = useState<"contract" | "start" | "live" | "unknown">("unknown");
  useEffect(() => {
    if (!transport || !hasFolder) return;
    let active = true;
    const refresh = async () => {
      try {
        const [contracts, sessions] = await Promise.all([
          transport.listContracts({ status: "active" }), transport.listSessions({}),
        ]);
        const current = sessions[0];
        const live = verified && current?.state === "active" && current.provenance === "real" && current.enforcementLevel === "enforced";
        if (active) setStep(live ? "live" : contracts.some(c => c.rules.some(r => r.enabled)) ? "start" : "contract");
      } catch {
        if (active) setStep("unknown");
      }
    };
    void refresh();
    const timer = setInterval(() => void refresh(), 3000);
    return () => { active = false; clearInterval(timer); };
  }, [transport, hasFolder, verified]);
  const guide = !hasFolder ? ["Choose a project folder", "Sessions"] as const
    : step === "contract" ? ["Draft and review a contract", "Contracts"] as const
    : step === "live" ? ["View live decisions", "Live Lens"] as const
    : [step === "start" ? "Start a session" : "Check session status", "Sessions"] as const;
  return (
    <div className="stack">
      <div className="card intro">
        <p className="strong">{simulated ? "Simulated session. Only the hook checks actions. Operating system limits are off." : verified ? VERIFIED_NOTE : UNVERIFIED_NOTE}</p>
        {hasFolder === false && <p>No workspace selected. No session is running.</p>}
        {step === "live" && <output>Claude is running with operating system limits.</output>}
        {onNavigate && status.platform === "macos" && !simulated ? (
          <>
            <p className="muted">Choose a folder → Draft and review rules → Start Claude → Watch decisions</p>
            <div className="toolbar">
              <button type="button" className="button button-primary" onClick={() => onNavigate(guide[1])}>{guide[0]}</button>
              {hasFolder && step === "start" && (
                <button type="button" className="button" onClick={() => onNavigate("Safety drill")}>Test your rules</button>
              )}
            </div>
          </>
        ) : <p className="muted">{NEXT}</p>}
      </div>
      {waiting !== undefined && <p>Waiting for your approval: {waiting}</p>}
      {hasFolder !== false && transport !== undefined && <Activity transport={transport} />}
      <section aria-labelledby="capabilities-heading">
        <h2 id="capabilities-heading">Capabilities</h2>
        <p className="hint">These are platform test results. Check Sessions to see which limits apply to a running agent.</p>
        <ul className="card-list capabilities">
          {status.enforcement.capabilities.map((capability) => (
            <li key={capability.name} className="card">
              <span className="strong">{capability.name.replace(/_/g, " ")}</span>
              <span className="muted">{capability.status}</span>
              <span className="tag">
                <Icon name={capability.verified ? "check" : "info"} />
                {capability.verified ? "Verified" : "Unverified"}
              </span>
            </li>
          ))}
        </ul>
        <p className="hint">
          Backend {status.backendVersion}, platform {status.platform}.
        </p>
      </section>
    </div>
  );
}
