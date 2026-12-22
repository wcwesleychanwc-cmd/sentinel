import { useEffect, useRef, useState, type ReactNode } from "react";
import type { ApprovalRequest, ApprovalStatus, Transport } from "@sentinel/shared-types";
import { errorLine } from "../components/errorLine";
import { ProvenanceBadge } from "../components/ProvenanceBadge";

const STATUS_TEXT: Record<ApprovalStatus, string> = {
  pending: "Pending",
  approved: "Approved",
  denied: "Denied",
  expired: "Expired",
};
const NOTE =
  "SENTINEL asks you before a risky action runs. Approving allows this one action once. If you don't answer in time, it is denied.";
// An unanswered request is denied after two minutes, so new ones must appear without a click.
const POLL_MS = 2000;
const LAPSED = "Expired — the action is denied.";

type Load = { state: "loading" } | { state: "ready"; approvals: ApprovalRequest[] } | { state: "error"; text: string };
type Resolution = "approve" | "deny";

/** m:ss, rounded up, never below 0:00. */
const formatLeft = (ms: number): string => {
  const seconds = Math.max(0, Math.ceil(ms / 1000));
  return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}`;
};

function ApprovalCard({
  approval,
  clock,
  sending,
  locked,
  onResolve,
}: {
  approval: ApprovalRequest;
  clock: number;
  sending: boolean;
  /** True while any resolve is in flight, so no approval gets a second request. */
  locked: boolean;
  onResolve: (approval: ApprovalRequest, resolution: Resolution) => void;
}) {
  // Display only: the backend stays authoritative, and a refresh shows its status.
  const left = Date.parse(approval.expiresAt) - clock;
  const open = approval.status === "pending" && left > 0;
  const lapsed = approval.status === "pending" && left <= 0;

  return (
    <li className="contract approval">
      <h3>{approval.summary}</h3>
      <p className="contract-meta">
        <span className="status">{lapsed ? "Expired" : STATUS_TEXT[approval.status]}</span>{" "}
        <ProvenanceBadge provenance={approval.provenance} />
      </p>
      <p className="muted">
        Session <code>{approval.sessionId}</code>, action <code>{approval.actionId}</code>
      </p>
      <p className="muted">
        Requested <time dateTime={approval.requestedAt}>{approval.requestedAt}</time>. Expires{" "}
        <time dateTime={approval.expiresAt}>{approval.expiresAt}</time>.
        {approval.resolvedAt !== undefined && (
          <>
            {" "}
            Resolved <time dateTime={approval.resolvedAt}>{approval.resolvedAt}</time>.
          </>
        )}
      </p>
      {open && (
        <>
          <p>{`Time left: ${formatLeft(left)}`}</p>
          <div className="editor-actions">
            <button
              type="button"
              className="button"
              aria-label={`Approve: ${approval.summary}`}
              disabled={locked}
              onClick={() => onResolve(approval, "approve")}
            >
              Approve
            </button>
            <button
              type="button"
              className="danger-button"
              aria-label={`Deny: ${approval.summary}`}
              disabled={locked}
              onClick={() => onResolve(approval, "deny")}
            >
              Deny
            </button>
            {sending && <span className="muted">Sending…</span>}
          </div>
        </>
      )}
      {lapsed && <output className="muted">{LAPSED}</output>}
    </li>
  );
}

/** Lists approval requests. Shows the backend's answer only after it resolves. The UI never decides and never retries. */
export function Approvals({ transport, now = Date.now }: { transport: Transport; now?: () => number }) {
  const [load, setLoad] = useState<Load>({ state: "loading" });
  const [reloads, setReloads] = useState(0);
  const [checkedAt, setCheckedAt] = useState<number | undefined>(undefined);
  // Bumped when a resolve starts and ends, so a list read before the answer never overwrites it.
  const resolves = useRef(0);
  const [clock, setClock] = useState(now);
  const [sendingId, setSendingId] = useState<string | undefined>(undefined);
  const [notice, setNotice] = useState("");
  const [alert, setAlert] = useState("");
  const noticeRef = useRef<HTMLOutputElement>(null);

  // A resolved card leaves the buttons that had focus, so move focus to the result.
  useEffect(() => {
    if (notice !== "") noticeRef.current?.focus();
  }, [notice]);

  useEffect(() => {
    const id = setInterval(() => setClock(now()), 1000);
    return () => clearInterval(id);
  }, [now]);

  useEffect(() => {
    let active = true;
    let busy = false;
    const check = async (): Promise<void> => {
      if (busy) return;
      busy = true;
      const before = resolves.current;
      let next: Load;
      try {
        next = { state: "ready", approvals: await transport.listApprovals({}) };
      } catch (err) {
        next = { state: "error", text: errorLine(err) };
      }
      busy = false;
      if (!active || resolves.current !== before) return;
      setClock(now());
      setCheckedAt(now());
      setLoad(next);
    };
    void check();
    const id = setInterval(() => void check(), POLL_MS);
    return () => {
      active = false;
      clearInterval(id);
    };
  }, [transport, reloads, now]);

  const resolve = async (approval: ApprovalRequest, resolution: Resolution): Promise<void> => {
    resolves.current += 1;
    setSendingId(approval.id);
    setNotice("");
    setAlert("");
    try {
      const updated = await transport.resolveApproval({ approvalId: approval.id, resolution });
      // The card takes the backend's copy, so its status and times are the backend's.
      setLoad((prev) =>
        prev.state === "ready"
          ? { state: "ready", approvals: prev.approvals.map((a) => (a.id === updated.id ? updated : a)) }
          : prev,
      );
      setNotice(`${updated.summary}: ${updated.status}.`);
    } catch (err) {
      setAlert(errorLine(err));
    } finally {
      resolves.current += 1;
      setSendingId(undefined);
    }
  };

  let body: ReactNode;
  if (load.state === "loading") {
    body = <p>Loading approvals…</p>;
  } else if (load.state === "error") {
    body = <p role="alert">{load.text}</p>;
  } else if (load.approvals.length === 0) {
    body = <p>No approval requests.</p>;
  } else {
    const pending = load.approvals.filter((a) => a.status === "pending");
    const resolved = load.approvals.filter((a) => a.status !== "pending");
    const card = (approval: ApprovalRequest) => (
      <ApprovalCard
        key={approval.id}
        approval={approval}
        clock={clock}
        sending={sendingId === approval.id}
        locked={sendingId !== undefined}
        onResolve={resolve}
      />
    );
    body = (
      <>
        {pending.length > 0 && (
          <>
            <h2>Waiting for you</h2>
            <ul className="contract-list">{pending.map(card)}</ul>
          </>
        )}
        {resolved.length > 0 && (
          <>
            <h2>Resolved</h2>
            <ul className="contract-list">{resolved.map(card)}</ul>
          </>
        )}
      </>
    );
  }

  return (
    <>
      <p>{NOTE}</p>
      <div className="toolbar">
        <button type="button" className="button" onClick={() => setReloads((n) => n + 1)}>
          Refresh
        </button>
        <span className="muted">
          Updates by itself.
          {checkedAt !== undefined && ` Last checked ${new Date(checkedAt).toLocaleTimeString()}.`}
        </span>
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
