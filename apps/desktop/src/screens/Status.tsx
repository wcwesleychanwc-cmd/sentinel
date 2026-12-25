import type { AppStatus, Transport } from "@sentinel/shared-types";
import { Activity } from "../components/Activity";
import { Icon } from "../components/Icon";

const NOTE = "SENTINEL asks you before risky actions. Nothing here is verified protection yet.";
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
  return (
    <div className="stack">
      <div className="card intro">
        <p className="strong">{NOTE}</p>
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
