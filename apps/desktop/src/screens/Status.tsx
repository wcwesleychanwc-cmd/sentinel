import type { AppStatus, Transport } from "@sentinel/shared-types";
import { Activity } from "../components/Activity";
import { Icon } from "../components/Icon";

const UNVERIFIED_NOTE = "SENTINEL asks you before risky actions. Nothing here is verified protection yet.";
const VERIFIED_NOTE =
  "SENTINEL asks you before risky actions. In a session you start here, your computer also limits the files and sites Claude can reach.";
const NEXT = "Start with the Safety drill. It checks your contract against known attacks and runs nothing.";

/** Shows the backend's status as it reports it. A capability reads as verified only when the backend says so. */
export function Status({
  status,
  waiting,
  transport,
  onOpenDrill,
}: {
  status: AppStatus;
  waiting: number | undefined;
  /** Without it, only the backend's own status is shown. */
  transport?: Transport;
  onOpenDrill?: () => void;
}) {
  // Only real data can say this, and only for a limit the backend reports as both enforced and verified.
  const verified =
    status.provenance === "real" && status.enforcement.capabilities.some((c) => c.verified && c.status === "enforced");
  return (
    <div className="stack">
      <div className="card intro">
        <p className="strong">{verified ? VERIFIED_NOTE : UNVERIFIED_NOTE}</p>
        <p className="muted">{NEXT}</p>
        {onOpenDrill !== undefined && (
          <button type="button" className="button button-primary" onClick={onOpenDrill}>
            Open the Safety drill
          </button>
        )}
      </div>
      {waiting !== undefined && <p>Waiting for your approval: {waiting}</p>}
      {transport !== undefined && <Activity transport={transport} />}
      <section aria-labelledby="capabilities-heading">
        <h2 id="capabilities-heading">Capabilities</h2>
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
