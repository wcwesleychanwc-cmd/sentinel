import type { AppStatus } from "@sentinel/shared-types";

const NOTE = "SENTINEL asks you before risky actions. Nothing here is verified protection yet.";

/** Shows the backend's status as it reports it. A capability reads as verified only when the backend says so. */
export function Status({ status, waiting }: { status: AppStatus; waiting: number | undefined }) {
  return (
    <>
      <p>{NOTE}</p>
      <p className="muted">
        Backend {status.backendVersion}, platform {status.platform}.
      </p>
      {waiting !== undefined && <p>Waiting for your approval: {waiting}</p>}
      <h2>Capabilities</h2>
      <ul className="rule-list">
        {status.enforcement.capabilities.map((capability) => (
          <li key={capability.name}>
            {`${capability.name.replace(/_/g, " ")}: ${capability.status}. ${capability.verified ? "Verified" : "Unverified"}.`}
          </li>
        ))}
      </ul>
    </>
  );
}
