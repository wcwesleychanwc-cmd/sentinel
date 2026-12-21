import { useEffect, useRef, useState, type ReactNode } from "react";
import type {
  ContractStatus,
  PolicyRule,
  ProposalSource,
  SecurityContract,
  Transport,
} from "@sentinel/shared-types";
import { BlastRadiusSection, type BlastRadiusEntry } from "../components/BlastRadius";
import { ConfirmControl } from "../components/ConfirmControl";
import { errorLine } from "../components/errorLine";
import { ProvenanceBadge } from "../components/ProvenanceBadge";
import { ContractEditor } from "./ContractEditor";

const STATUSES: ContractStatus[] = ["proposed", "active", "superseded", "revoked"];
// "proposed" is generated, not authorized. Only "active" is described as active.
const STATUS_TEXT: Record<ContractStatus, string> = {
  proposed: "Proposed — not authorized",
  active: "Active",
  superseded: "Superseded",
  revoked: "Revoked",
};
const SOURCE_TEXT: Record<ProposalSource, string> = {
  template: "Template",
  local_model: "Local model",
  cloud_model: "Cloud model",
  claude_code: "Claude Code account",
  codex: "Codex account",
};
const WHOLE_CONSEQUENCE =
  "All rules stop allowing actions from the next request, and every active session using this contract is stopped. This cannot be undone here.";
const RULE_CONSEQUENCE = "This rule stops applying from the next request. Sessions keep running.";

type Load = { state: "loading" } | { state: "ready"; contracts: SecurityContract[] } | { state: "error"; text: string };

export function Contracts({ transport }: { transport: Transport }) {
  const [filter, setFilter] = useState<ContractStatus | "">("");
  const [load, setLoad] = useState<Load>({ state: "loading" });
  // The contract or rule id being revoked; every revoke control is disabled while one is in flight.
  const [pendingKey, setPendingKey] = useState<string | undefined>(undefined);
  const [notice, setNotice] = useState("");
  const [alert, setAlert] = useState("");
  const [editing, setEditing] = useState(false);
  const noticeRef = useRef<HTMLOutputElement>(null);
  const newRef = useRef<HTMLButtonElement>(null);
  const returnToNew = useRef(false);
  // Diffs per contract id, kept while this screen is mounted. Cleared when contracts change (see revoke and created).
  const [blastCache] = useState(() => new Map<string, BlastRadiusEntry>());
  const [blastRevision, setBlastRevision] = useState(0);

  // A successful revoke removes the button that had focus, so move focus to the result.
  useEffect(() => {
    if (notice !== "") noticeRef.current?.focus();
  }, [notice]);

  // Cancel unmounts the editor, so focus goes back to "New contract" once the list is rendered again.
  useEffect(() => {
    if (!editing && returnToNew.current) {
      returnToNew.current = false;
      newRef.current?.focus();
    }
  }, [editing]);

  useEffect(() => {
    let active = true;
    transport.listContracts(filter === "" ? {} : { status: filter }).then(
      (contracts) => {
        if (active) setLoad({ state: "ready", contracts });
      },
      (err: unknown) => {
        if (active) setLoad({ state: "error", text: errorLine(err) });
      },
    );
    return () => {
      active = false;
    };
  }, [transport, filter]);

  // Success is shown only after the backend resolves, and the list takes the backend's copy of the contract.
  const revoke = async (contract: SecurityContract, ruleId?: string): Promise<void> => {
    setPendingKey(ruleId ?? contract.id);
    setNotice("");
    setAlert("");
    try {
      const response = await transport.revokePermissions(
        ruleId === undefined ? { contractId: contract.id } : { contractId: contract.id, ruleIds: [ruleId] },
      );
      setLoad((prev) =>
        prev.state === "ready"
          ? {
              state: "ready",
              contracts: prev.contracts
                .map((c) => (c.id === response.contract.id ? response.contract : c))
                .filter((c) => filter === "" || c.status === filter),
            }
          : prev,
      );
      // A revoke changes the rules, and possibly which contract a proposal is compared with, so drop every cached diff.
      blastCache.clear();
      setBlastRevision((n) => n + 1);
      setNotice(
        `Revoked ${response.revokedRuleIds.length} rule(s) of ${response.contract.name}. Status: ${response.contract.status}.`,
      );
    } catch (err) {
      setAlert(errorLine(err));
    } finally {
      setPendingKey(undefined);
    }
  };

  // Success is shown only after the backend resolves (the editor calls this from its own promise). The new
  // contract goes to the top of the list, unless the status filter would hide it.
  const created = (contract: SecurityContract): void => {
    setEditing(false);
    setAlert("");
    blastCache.clear();
    setNotice(`Created ${contract.name}. Status: ${contract.status}.`);
    setLoad((prev) =>
      prev.state === "ready" && (filter === "" || filter === contract.status)
        ? { state: "ready", contracts: [contract, ...prev.contracts.filter((c) => c.id !== contract.id)] }
        : prev,
    );
  };

  if (editing) {
    return (
      <ContractEditor
        transport={transport}
        onCreated={created}
        onCancel={() => {
          returnToNew.current = true;
          setEditing(false);
        }}
      />
    );
  }

  let body: ReactNode;
  if (load.state === "loading") {
    body = <p>Loading contracts…</p>;
  } else if (load.state === "error") {
    body = <p role="alert">{load.text}</p>;
  } else if (load.contracts.length === 0) {
    body = <p>No contracts yet.</p>;
  } else {
    body = (
      <ul className="contract-list">
        {load.contracts.map((contract) => (
          <li key={contract.id} className="contract">
            <h2>{contract.name}</h2>
            <p className="contract-meta">
              <span className={contract.status === "proposed" ? "status status-proposed" : "status"}>
                {STATUS_TEXT[contract.status]}
              </span>{" "}
              <ProvenanceBadge provenance={contract.provenance} />
              {contract.proposalSource !== undefined && (
                <span className="muted"> Source: {SOURCE_TEXT[contract.proposalSource]}</span>
              )}
            </p>
            <p className="muted">
              {contract.rules.length} rule(s). Updated <time dateTime={contract.updatedAt}>{contract.updatedAt}</time>
            </p>
            {contract.status === "active" && (
              <ConfirmControl
                label="Revoke contract…"
                busyLabel="Revoking…"
                name={`Revoke contract ${contract.name}`}
                title={`Revoke contract ${contract.name}?`}
                consequence={WHOLE_CONSEQUENCE}
                confirmLabel="Revoke"
                busy={pendingKey === contract.id}
                disabled={pendingKey !== undefined}
                danger
                onConfirm={() => revoke(contract)}
              />
            )}
            <ul className="rule-list">
              {contract.rules.map((rule: PolicyRule) => (
                <li key={rule.id}>
                  <span>
                    Effect: <code>{rule.effect}</code>, action: <code>{rule.actionKind}</code>, resource:{" "}
                    <code>{rule.resource}</code>, {rule.enabled ? "enabled" : "disabled"}
                  </span>
                  {rule.description !== undefined && <span className="muted">{rule.description}</span>}
                  {/* Only allow rules: revoking a deny or require_approval rule would remove a restriction. */}
                  {contract.status === "active" && rule.enabled && rule.effect === "allow" && (
                    <ConfirmControl
                      label="Revoke rule…"
                      busyLabel="Revoking…"
                      name={`Revoke rule ${rule.resource}`}
                      title={`Revoke rule ${rule.resource}?`}
                      consequence={RULE_CONSEQUENCE}
                      confirmLabel="Revoke"
                      busy={pendingKey === rule.id}
                      disabled={pendingKey !== undefined}
                      danger
                      onConfirm={() => revoke(contract, rule.id)}
                    />
                  )}
                </li>
              ))}
            </ul>
            <BlastRadiusSection
              transport={transport}
              contract={contract}
              cache={blastCache}
              revision={blastRevision}
            />
          </li>
        ))}
      </ul>
    );
  }

  return (
    <>
      <div className="toolbar">
        <button type="button" className="button" ref={newRef} onClick={() => setEditing(true)}>
          New contract
        </button>
      </div>
      <div className="filter-row">
        <label htmlFor="contract-status">Status</label>
        <select
          id="contract-status"
          value={filter}
          onChange={(event) => {
            setLoad({ state: "loading" });
            setFilter(event.target.value as ContractStatus | "");
          }}
        >
          <option value="">All</option>
          {STATUSES.map((status) => (
            <option key={status} value={status}>
              {status}
            </option>
          ))}
        </select>
      </div>
      <output className="notice" ref={noticeRef} tabIndex={-1}>
        {notice}
      </output>
      {alert !== "" && (
        <p role="alert" className="notice-error">
          {alert}
        </p>
      )}
      {body}
    </>
  );
}
