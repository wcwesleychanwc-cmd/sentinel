import type { AppStatus, CapabilityName, Transport } from "@sentinel/shared-types";
import { Activity } from "../components/Activity";
import { Icon } from "../components/Icon";

const UNVERIFIED_NOTE = "SENTINEL asks you before risky actions. Nothing here is verified protection yet.";
const VERIFIED_NOTE =
  "SENTINEL asks you before risky actions. In a session you start here, your computer also limits the files and sites Claude can reach.";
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
  // The sentence names files and sites, so real data must report both limits as enforced and verified.
  const holds = (name: CapabilityName): boolean =>
    status.enforcement.capabilities.some((c) => c.name === name && c.verified && c.status === "enforced");
  const verified =
    status.provenance === "real" && holds("file_access_control") && holds("network_egress_control");
  return (
    <>
      <div className="intro">
        <div>
          <p>{verified ? VERIFIED_NOTE : UNVERIFIED_NOTE}</p>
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
