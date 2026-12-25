import type { AppStatus, Transport } from "@sentinel/shared-types";
import { Activity } from "../components/Activity";
import { Icon } from "../components/Icon";

const NOTE = "SENTINEL asks you before risky actions. Nothing here is verified protection yet.";
const NEXT = "Start with the Safety drill. It checks your contract against known attacks and runs nothing.";

/** Shows the backend's status as it reports it. A capability reads as verified only when the backend says so. */
export function Status({
  status,
  transport,
  onOpenDrill,
}: {
  status: AppStatus;
  /** Without it, only the backend's own status is shown. */
  transport?: Transport;
  onOpenDrill?: () => void;
}) {
  return (
    <>
      <div className="intro">
        <div>
          <p>{NOTE}</p>
          <p className="muted">{NEXT}</p>
        </div>
        {onOpenDrill !== undefined && (
          <button type="button" className="button button-primary" onClick={onOpenDrill}>
            Open the Safety drill
          </button>
        )}
      </div>
      <div className="status-grid">
        {transport !== undefined && <Activity transport={transport} />}
        <section className="status-wide" aria-labelledby="capabilities-heading">
          <h2 id="capabilities-heading">Capabilities</h2>
          <ul className="capabilities">
            {status.enforcement.capabilities.map((capability) => (
              <li key={capability.name}>
                <span className="capability-name">{capability.name.replace(/_/g, " ")}</span>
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
    </>
  );
}
