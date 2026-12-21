import { useEffect, useState } from "react";
import type { PermissionGraph, SecurityContract, Transport } from "@sentinel/shared-types";
import { errorLine } from "./errorLine";
import { ProvenanceBadge } from "./ProvenanceBadge";

const EFFECT_TEXT = new Map<string, string>([
  ["allow", "Allow"],
  ["deny", "Deny"],
  ["require_approval", "Needs approval"],
]);

// Every edge lands in exactly one group. Anything the backend did not name lands in "Unknown change".
const GROUPS: { title: string; className: string; includes: (change: string) => boolean }[] = [
  { title: "Added", className: "blast-added", includes: (change) => change === "added" },
  { title: "Removed", className: "blast-removed", includes: (change) => change === "removed" },
  { title: "Unchanged", className: "blast-unchanged", includes: (change) => change === "unchanged" },
  {
    title: "Unknown change",
    className: "blast-unknown",
    includes: (change) => !["added", "removed", "unchanged"].includes(change),
  },
];

/** Lists the backend's PermissionGraph edges as they are. It never merges, dedupes or recomputes exposure. */
export function BlastRadius({ graph }: { graph: PermissionGraph }) {
  const labels = new Map<string, string>(graph.nodes.map((node) => [node.id, node.label] as const));
  const label = (id: string): string => labels.get(id) ?? id;
  const groups = GROUPS.map((group) => ({
    ...group,
    edges: graph.edges.filter((edge) => group.includes(edge.change)),
  })).filter((group) => group.edges.length > 0);

  return (
    <div className="blast-radius">
      <ProvenanceBadge provenance={graph.provenance} />
      <p className="muted">Computed by the backend. This view only lists it.</p>
      {groups.length === 0 && <p>No permissions in this contract.</p>}
      {groups.map((group) => (
        <div key={group.title} className={`blast-group ${group.className}`}>
          <h3>{`${group.title} (${group.edges.length})`}</h3>
          <ul className="blast-edges">
            {group.edges.map((edge, index) => (
              <li key={index}>
                {`${EFFECT_TEXT.get(edge.effect) ?? edge.effect} ${label(edge.from)} → ${label(edge.to)}`}
              </li>
            ))}
          </ul>
        </div>
      ))}
    </div>
  );
}

/** A diff for one contract. `baseName` is set when the contract was compared with an active contract. */
export type BlastRadiusEntry = { baseName?: string; graph: PermissionGraph };

type PanelLoad = { state: "loading" } | { state: "ready"; entry: BlastRadiusEntry } | { state: "error"; text: string };

/** Toggle plus panel for one contract card. The panel is only mounted while open, so it loads on first open. */
export function BlastRadiusSection({
  transport,
  contract,
  cache,
  revision,
  defaultOpen = false,
}: {
  transport: Transport;
  contract: SecurityContract;
  cache: Map<string, BlastRadiusEntry>;
  /** Changing this remounts an open panel so it reloads (the screen bumps it after a revoke). */
  revision: number;
  /** For a screen that shows the diff straight away. */
  defaultOpen?: boolean;
}) {
  const [open, setOpen] = useState(defaultOpen);
  const panelId = `blast-${contract.id}`;

  return (
    <div className="blast-section">
      <button
        type="button"
        className="button"
        aria-expanded={open}
        aria-controls={panelId}
        onClick={() => setOpen((value) => !value)}
      >
        {open ? "Hide blast radius" : "Show blast radius"}
      </button>
      <div id={panelId} className="blast-panel" hidden={!open}>
        {open && <BlastRadiusPanel key={revision} transport={transport} contract={contract} cache={cache} />}
      </div>
    </div>
  );
}

function BlastRadiusPanel({
  transport,
  contract,
  cache,
}: {
  transport: Transport;
  contract: SecurityContract;
  cache: Map<string, BlastRadiusEntry>;
}) {
  const [load, setLoad] = useState<PanelLoad>(() => {
    const entry = cache.get(contract.id);
    return entry === undefined ? { state: "loading" } : { state: "ready", entry };
  });

  useEffect(() => {
    if (cache.has(contract.id)) return;
    let active = true;
    const fetchEntry = async (): Promise<BlastRadiusEntry> => {
      // A proposal is compared with the newest active contract of its agent, so it shows what is in force.
      const base =
        contract.status === "active"
          ? undefined
          : (await transport.listContracts({ agentId: contract.agentId, status: "active" })).find(
              (candidate) => candidate.status === "active" && candidate.agentId === contract.agentId,
            );
      const graph = await transport.calculatePermissionDiff(
        base === undefined
          ? { targetContractId: contract.id }
          : { targetContractId: contract.id, baseContractId: base.id },
      );
      return { baseName: base?.name, graph };
    };
    fetchEntry().then(
      (entry) => {
        cache.set(contract.id, entry);
        if (active) setLoad({ state: "ready", entry });
      },
      (err: unknown) => {
        if (active) setLoad({ state: "error", text: errorLine(err) });
      },
    );
    return () => {
      active = false;
    };
  }, [transport, cache, contract.id, contract.agentId, contract.status]);

  if (load.state === "loading") return <p>Calculating blast radius…</p>;
  if (load.state === "error") return <p role="alert" className="notice-error">{load.text}</p>;
  return (
    <>
      <p className="muted">
        {load.entry.baseName === undefined
          ? "No base contract: every permission is listed as added."
          : `Compared with ${load.entry.baseName} (active).`}
      </p>
      <BlastRadius graph={load.entry.graph} />
    </>
  );
}
