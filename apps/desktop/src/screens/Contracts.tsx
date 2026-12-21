import { useEffect, useRef, useState, type ReactNode } from "react";
import { Button, Dialog, DialogTrigger, Heading, Modal } from "react-aria-components";
import type {
  ContractStatus,
  ErrorEnvelope,
  PolicyRule,
  ProposalSource,
  SecurityContract,
  Transport,
} from "@sentinel/shared-types";
import { ProvenanceBadge } from "../components/ProvenanceBadge";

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
};
const WHOLE_CONSEQUENCE =
  "All rules stop allowing actions from the next request, and every active session using this contract is stopped. This cannot be undone here.";
const RULE_CONSEQUENCE = "This rule stops applying from the next request. Sessions keep running.";

type Load = { state: "loading" } | { state: "ready"; contracts: SecurityContract[] } | { state: "error"; text: string };

// Fail closed: anything that is not an ErrorEnvelope is shown as an internal error.
const errorLine = (err: unknown): string => {
  const envelope: ErrorEnvelope =
    typeof err === "object" && err !== null && "code" in err && "message" in err
      ? (err as ErrorEnvelope)
      : { code: "internal", message: "Unexpected error." };
  return `Error: ${envelope.code}: ${envelope.message}`;
};

function RevokeControl({
  label,
  name,
  title,
  consequence,
  busy,
  onRevoke,
}: {
  label: string;
  /** Accessible name; starts with the visible label so each button is distinct. */
  name: string;
  title: string;
  consequence: string;
  busy: boolean;
  onRevoke: () => Promise<void>;
}) {
  const [open, setOpen] = useState(false);
  return (
    <DialogTrigger isOpen={open} onOpenChange={setOpen}>
      <Button className="danger-button" isDisabled={busy} aria-label={busy ? undefined : name}>
        {busy ? "Revoking…" : label}
      </Button>
      <Modal className="modal" isDismissable={!busy} isKeyboardDismissDisabled={busy}>
        <Dialog role="alertdialog" className="dialog">
          {({ close }) => (
            <>
              <Heading slot="title" level={2}>
                {title}
              </Heading>
              <p>{consequence}</p>
              <div className="dialog-actions">
                <Button className="button" onPress={close} isDisabled={busy}>
                  Cancel
                </Button>
                <Button
                  className="danger-button"
                  isDisabled={busy}
                  onPress={async () => {
                    await onRevoke();
                    close();
                  }}
                >
                  {busy ? "Revoking…" : "Revoke"}
                </Button>
              </div>
            </>
          )}
        </Dialog>
      </Modal>
    </DialogTrigger>
  );
}

export function Contracts({ transport }: { transport: Transport }) {
  const [filter, setFilter] = useState<ContractStatus | "">("");
  const [load, setLoad] = useState<Load>({ state: "loading" });
  const [pending, setPending] = useState(false);
  const [notice, setNotice] = useState("");
  const [alert, setAlert] = useState("");
  const noticeRef = useRef<HTMLParagraphElement>(null);

  // A successful revoke removes the button that had focus, so move focus to the result.
  useEffect(() => {
    if (notice !== "") noticeRef.current?.focus();
  }, [notice]);

  useEffect(() => {
    let active = true;
    setLoad({ state: "loading" });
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
    setPending(true);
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
              contracts: prev.contracts.map((c) => (c.id === response.contract.id ? response.contract : c)),
            }
          : prev,
      );
      setNotice(
        `Revoked ${response.revokedRuleIds.length} rule(s) of ${response.contract.name}. Status: ${response.contract.status}.`,
      );
    } catch (err) {
      setAlert(errorLine(err));
    } finally {
      setPending(false);
    }
  };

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
              <RevokeControl
                label="Revoke contract…"
                name={`Revoke contract ${contract.name}`}
                title={`Revoke contract ${contract.name}?`}
                consequence={WHOLE_CONSEQUENCE}
                busy={pending}
                onRevoke={() => revoke(contract)}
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
                  {contract.status === "active" && rule.enabled && (
                    <RevokeControl
                      label="Revoke rule…"
                      name={`Revoke rule ${rule.resource}`}
                      title={`Revoke rule ${rule.resource}?`}
                      consequence={RULE_CONSEQUENCE}
                      busy={pending}
                      onRevoke={() => revoke(contract, rule.id)}
                    />
                  )}
                </li>
              ))}
            </ul>
          </li>
        ))}
      </ul>
    );
  }

  return (
    <>
      <div className="filter-row">
        <label htmlFor="contract-status">Status</label>
        <select
          id="contract-status"
          value={filter}
          onChange={(event) => setFilter(event.target.value as ContractStatus | "")}
        >
          <option value="">All</option>
          {STATUSES.map((status) => (
            <option key={status} value={status}>
              {status}
            </option>
          ))}
        </select>
      </div>
      <p role="status" className="notice" ref={noticeRef} tabIndex={-1}>
        {notice}
      </p>
      {alert !== "" && (
        <p role="alert" className="notice-error">
          {alert}
        </p>
      )}
      {body}
    </>
  );
}
