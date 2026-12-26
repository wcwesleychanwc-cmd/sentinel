import { useEffect, useRef, useState, type ReactNode } from "react";
import type { ContractStatus, PolicyRule, SecurityContract, Transport } from "@sentinel/shared-types";
import { BlastRadiusSection, type BlastRadiusEntry } from "../components/BlastRadius";
import { ConfirmControl } from "../components/ConfirmControl";
import { errorLine } from "../components/errorLine";
import { ProvenanceBadge } from "../components/ProvenanceBadge";
import { RuleLine } from "../components/RuleLine";
import { RuleUsageSection } from "../components/RuleUsageSection";
import { plural } from "../components/plural";
import { Time } from "../components/Time";
import { saveProfile } from "../contracts/profiles";
import { SOURCE_TEXT } from "../contracts/sourceText";
import { ContractEditor } from "./ContractEditor";
import { DraftContract } from "./DraftContract";

const STATUSES: ContractStatus[] = ["proposed", "active", "superseded", "revoked"];
// "proposed" is generated, not authorized. Only "active" is described as active.
const STATUS_TEXT: Record<ContractStatus, string> = {
  proposed: "Proposed — not authorized",
  active: "Active",
  superseded: "Superseded",
  revoked: "Revoked",
};
const WHOLE_CONSEQUENCE =
  "All rules stop allowing actions from the next request, and every active session using this contract is stopped. This cannot be undone here.";
const RULE_CONSEQUENCE = "File permission changes stop the session. Other changes apply from the next request.";
// Contract ids and rule ids never equal this, so the bulk remove cannot mark another control busy.
const BULK_REVOKE_KEY = "bulk-revoke";

type Load = { state: "loading" } | { state: "ready"; contracts: SecurityContract[] } | { state: "error"; text: string };

/** `visible` is false while the section is hidden but kept mounted, so nothing here may take focus then. */
export function Contracts({ transport, visible = true }: { transport: Transport; visible?: boolean }) {
  const [filter, setFilter] = useState<ContractStatus | "">("");
  const [search, setSearch] = useState("");
  const [load, setLoad] = useState<Load>({ state: "loading" });
  // The contract or rule id being revoked; every revoke control is disabled while one is in flight.
  const [pendingKey, setPendingKey] = useState<string | undefined>(undefined);
  const [notice, setNotice] = useState("");
  const [alert, setAlert] = useState("");
  const [view, setView] = useState<"list" | "editor" | "draft">("list");
  // Bumped to reload the list from the backend (after a create, or after a draft is cancelled).
  const [reloads, setReloads] = useState(0);
  const noticeRef = useRef<HTMLOutputElement>(null);
  const newRef = useRef<HTMLButtonElement>(null);
  const draftRef = useRef<HTMLButtonElement>(null);
  const returnFocusTo = useRef<"new" | "draft" | null>(null);
  // Diffs per contract id, kept while this screen is mounted. Cleared when contracts change (see revoke and created).
  const [blastCache] = useState(() => new Map<string, BlastRadiusEntry>());
  const [blastRevision, setBlastRevision] = useState(0);

  // A successful revoke removes the button that had focus, so move focus to the result.
  useEffect(() => {
    if (notice !== "") noticeRef.current?.focus();
  }, [notice]);

  // Cancel unmounts the editor or draft screen, so focus goes back to the button that opened it.
  useEffect(() => {
    if (view === "list" && returnFocusTo.current !== null) {
      (returnFocusTo.current === "new" ? newRef : draftRef).current?.focus();
      returnFocusTo.current = null;
    }
  }, [view]);

  // The safety drill can add rules while this screen is hidden, so every return to it reads the contracts again.
  const wasVisible = useRef(visible);
  useEffect(() => {
    const returned = visible && !wasVisible.current;
    wasVisible.current = visible;
    if (!returned) return;
    blastCache.clear();
    setBlastRevision((n) => n + 1);
    setReloads((n) => n + 1);
  }, [visible, blastCache]);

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
  }, [transport, filter, reloads]);

  // Success is shown only after the backend resolves, and the list takes the backend's copy of the contract.
  // `key` names the one control that is busy: the contract, a rule, or the bulk remove.
  const revoke = async (contract: SecurityContract, ruleIds?: string[], key: string = contract.id): Promise<void> => {
    setPendingKey(key);
    setNotice("");
    setAlert("");
    try {
      const response = await transport.revokePermissions(
        ruleIds === undefined ? { contractId: contract.id } : { contractId: contract.id, ruleIds },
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
        `Revoked ${plural(response.revokedRuleIds.length, "rule")} of ${response.contract.name}. Status: ${response.contract.status}.`,
      );
    } catch (err) {
      setAlert(errorLine(err));
    } finally {
      setPendingKey(undefined);
    }
  };

  // Keeps the rules of any contract, one drafted by AI too, for the profile list in New contract.
  const keepAsProfile = async (contract: SecurityContract): Promise<void> => {
    setNotice("");
    setAlert("");
    try {
      const { workspaceRoot } = await transport.getWorkspace({});
      const error =
        workspaceRoot === undefined
          ? "Choose the folder Claude works in on Sessions first."
          : saveProfile(contract.name, contract.rules, workspaceRoot);
      if (error === "") setNotice(`Saved ${contract.name} as a profile. Find it under New contract, in My profiles.`);
      else setAlert(error);
    } catch (err) {
      setAlert(errorLine(err));
    }
  };

  // Success is shown only after the backend resolves (both screens call this from their own promise). Creating
  // supersedes the previous active contract, so the list is reloaded rather than edited here. The filter goes
  // back to All, so the new contract cannot be hidden by a status it does not have.
  const created = (contract: SecurityContract): void => {
    setView("list");
    setAlert("");
    blastCache.clear();
    setBlastRevision((n) => n + 1);
    setNotice(`Created ${contract.name}. Status: ${contract.status}.`);
    setFilter("");
    setSearch("");
    setReloads((n) => n + 1);
  };

  if (view === "editor") {
    return (
      <ContractEditor
        transport={transport}
        onCreated={created}
        onCancel={() => {
          returnFocusTo.current = "new";
          setView("list");
        }}
      />
    );
  }

  // Proposals are never listed, so this reload only refreshes what the list already shows.
  if (view === "draft") {
    return (
      <DraftContract
        transport={transport}
        visible={visible}
        onCreated={created}
        onCancel={() => {
          returnFocusTo.current = "draft";
          setView("list");
          setReloads((n) => n + 1);
        }}
      />
    );
  }

  const wanted = search.trim().toLowerCase();
  const shown =
    load.state === "ready"
      ? load.contracts.filter((contract) =>
          [contract.name, ...contract.rules.flatMap((r) => [r.effect, r.actionKind, r.resource, r.description ?? ""])].some(
            (text) => text.toLowerCase().includes(wanted),
          ),
        )
      : [];

  let body: ReactNode;
  if (load.state === "loading") {
    body = <p>Loading contracts…</p>;
  } else if (load.state === "error") {
    body = <p role="alert">{load.text}</p>;
  } else if (load.contracts.length === 0) {
    body = <p>{filter === "" ? "No contracts yet." : "No contracts with this status."}</p>;
  } else if (shown.length === 0) {
    body = <p>No contract matches your search.</p>;
  } else {
    body = (
      <ul className="contract-list">
        {shown.map((contract) => (
          <li key={contract.id} className="contract">
            <div className="contract-head">
              <h2>{contract.name}</h2>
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
            </div>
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
              {plural(contract.rules.length, "rule")}. Updated <Time value={contract.updatedAt} />
            </p>
            <ul className="rule-list">
              {contract.rules.map((rule: PolicyRule) => (
                <li key={rule.id}>
                  <RuleLine {...rule} />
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
                      onConfirm={() => revoke(contract, [rule.id], rule.id)}
                    />
                  )}
                </li>
              ))}
            </ul>
            <div className="contract-tools">
              {contract.status === "active" && (
                // Keyed on the revision and updatedAt, so a usage result from before a change is dropped, not shown.
                <RuleUsageSection
                  key={`${blastRevision}-${contract.updatedAt}`}
                  transport={transport}
                  contract={contract}
                  busy={pendingKey === BULK_REVOKE_KEY}
                  disabled={pendingKey !== undefined}
                  onRemove={(ruleIds) => revoke(contract, ruleIds, BULK_REVOKE_KEY)}
                />
              )}
              <BlastRadiusSection
                transport={transport}
                contract={contract}
                cache={blastCache}
                revision={blastRevision}
              />
              {contract.rules.length > 0 && (
                <button
                  type="button"
                  className="button"
                  aria-label={`Save as profile: ${contract.name}`}
                  onClick={() => void keepAsProfile(contract)}
                >
                  Save as profile
                </button>
              )}
            </div>
          </li>
        ))}
      </ul>
    );
  }

  return (
    <>
      <p>A contract lists what Claude may do. Anything it doesn't allow is denied.</p>
      <div className="toolbar">
        <button type="button" className="button button-primary" ref={newRef} onClick={() => setView("editor")}>
          New contract
        </button>
        <button type="button" className="button" ref={draftRef} onClick={() => setView("draft")}>
          Draft with AI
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
        <input
          type="search"
          aria-label="Search contracts and rules"
          placeholder="Search contracts and rules"
          value={search}
          onChange={(event) => setSearch(event.target.value)}
        />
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
