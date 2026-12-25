import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import type { ApprovalRequest, ApprovalStatus, Transport } from "@sentinel/shared-types";
import { CopyButton } from "../components/CopyButton";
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
export const POLL_MS = 2000;
// Clicks are ignored for this long after the cards move, so a double click cannot answer the card that slides under it.
const SETTLE_MS = 700;
const LAPSED = "Expired — the action is denied.";

// A ready list can carry the error of a failed check: the last good list stays on screen under it.
type Load =
  | { state: "loading" }
  | { state: "ready"; approvals: ApprovalRequest[]; error?: string }
  | { state: "error"; text: string };
type Resolution = "approve" | "deny";

/** m:ss, rounded up, never below 0:00. */
const formatLeft = (ms: number): string => {
  const seconds = Math.max(0, Math.ceil(ms / 1000));
  return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}`;
};

/** A pending request whose window is still open. Its buttons are shown only while this holds. */
const isOpen = (approval: ApprovalRequest, clock: number): boolean =>
  approval.status === "pending" && Date.parse(approval.expiresAt) - clock > 0;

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
  const open = isOpen(approval, clock);
  const lapsed = approval.status === "pending" && left <= 0;
  const windowMs = Date.parse(approval.expiresAt) - Date.parse(approval.requestedAt);
  // Said twice at most, not on every tick (DESIGN.md).
  const warning = !open || left > 60_000 ? "" : left > 20_000 ? "Less than a minute left" : "Less than 20 seconds left";

  return (
    <li className="contract approval">
      <h3>{approval.summary}</h3>
      <span className="sr-only" aria-live="polite">
        {warning === "" ? "" : `${warning} to answer: ${approval.summary}`}
      </span>
      <p className="contract-meta">
        <span className="status">{lapsed ? "Expired" : STATUS_TEXT[approval.status]}</span>{" "}
        <ProvenanceBadge provenance={approval.provenance} />
      </p>
      <p className="muted">
        Session <code>{approval.sessionId}</code>, action <code>{approval.actionId}</code>
        <CopyButton value={approval.actionId} what="action id" />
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
          <p className="countdown">{`Time left: ${formatLeft(left)}`}</p>
          <div className="time-bar" aria-hidden="true">
            <span style={{ width: `${Math.min(100, (left / windowMs) * 100)}%` }} />
          </div>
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
export function Approvals({
  transport,
  now = Date.now,
  above = "",
}: {
  transport: Transport;
  now?: () => number;
  /** The banner text the app shows above this screen. A change moves the cards, so it starts the settle window. */
  above?: string;
}) {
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
  const alertRef = useRef<HTMLParagraphElement>(null);
  // Each pending card as it is drawn, with whether its buttons show. Used to spot cards that move.
  const pendingDrawn =
    load.state === "ready"
      ? load.approvals.filter((a) => a.status === "pending").map((a) => `${a.id}:${isOpen(a, clock)}`)
      : [];
  const shownPending = useRef<string[]>([]);
  // performance.now(), not the countdown clock: tests freeze that clock, and the guard must still run.
  const settledUntil = useRef(0);
  const pollError = load.state === "ready" && load.error !== undefined;
  const shownPollError = useRef(false);
  const shownAbove = useRef(above);

  // A resolved card leaves the buttons that had focus, so move focus to the result.
  useEffect(() => {
    if (notice !== "") noticeRef.current?.focus();
  }, [notice]);

  // The pressed button lost focus while it was disabled. The error takes it, never a button that could be pressed again.
  useEffect(() => {
    if (alert !== "") alertRef.current?.focus();
  }, [alert]);

  // Runs on every commit, before paint, so the guard starts with the new layout. An appended request
  // keeps every earlier card in place, so it is not a move. An error line that appears or clears also
  // pushes the cards down, so it starts the window too.
  useLayoutEffect(() => {
    if (
      shownPending.current.some((key, i) => pendingDrawn[i] !== key) ||
      shownPollError.current !== pollError ||
      shownAbove.current !== above
    ) {
      settledUntil.current = performance.now() + SETTLE_MS;
    }
    shownPending.current = pendingDrawn;
    shownPollError.current = pollError;
    shownAbove.current = above;
  });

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
      // A failed check keeps the last good list, so no card (and no Deny button) disappears on one bad poll.
      setLoad((prev) => (next.state === "error" && prev.state === "ready" ? { ...prev, error: next.text } : next));
    };
    void check();
    const id = setInterval(() => void check(), POLL_MS);
    return () => {
      active = false;
      clearInterval(id);
    };
  }, [transport, reloads, now]);

  const resolve = async (approval: ApprovalRequest, resolution: Resolution): Promise<void> => {
    if (performance.now() < settledUntil.current) return;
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
      // The result text and the card's move land with this answer, so the list settles from here.
      settledUntil.current = performance.now() + SETTLE_MS;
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
        <p role="alert" className="notice-error" ref={alertRef} tabIndex={-1}>
          {alert}
        </p>
      )}
      {load.state === "ready" && load.error !== undefined && (
        <p role="alert" className="notice-error">
          {`${load.error} Showing the last list.`}
        </p>
      )}
      {body}
    </>
  );
}
