import { useEffect, useRef, useState } from "react";
import type { PolicyDecision, SecurityEvent, Transport } from "@sentinel/shared-types";
import { DecisionDetail } from "../components/DecisionDetail";
import { errorLine } from "../components/errorLine";
import { ProvenanceBadge } from "../components/ProvenanceBadge";
import { POLL_MS } from "./Approvals";

// The feed keeps the newest events only. The counts are taken from the same events, so they match the list.
const LIMIT = 500;
const HISTORY_LIMIT = 200;
const ANNOUNCE_MS = 5000;
const NO_SESSION = "No session yet. Start one on the Sessions screen.";
const LIVE_OFF = "Live updates are off. Checking every few seconds.";

type Outcome = "allowed" | "blocked" | "approved" | "waiting" | "info" | "warning";
const OUTCOME_TEXT: Record<Outcome, string> = {
  allowed: "Allowed",
  blocked: "Blocked",
  approved: "Approved by you",
  waiting: "Waiting for you",
  info: "Info",
  warning: "Warning",
};
// Colour is a second cue: each outcome has its text. Red marks what was blocked, amber what waits for you.
const OUTCOME_CLASS: Partial<Record<Outcome, string>> = { blocked: "outcome-blocked", waiting: "outcome-act" };

const timeOf = (event: SecurityEvent): number => {
  const time = Date.parse(event.occurredAt);
  return Number.isNaN(time) ? Number.NEGATIVE_INFINITY : time;
};

/** Newest first, with at most LIMIT events. An event with an unreadable time sorts last. */
const newestFirst = (events: SecurityEvent[]): SecurityEvent[] =>
  [...events]
    .sort((a, b) => (timeOf(b) > timeOf(a) ? 1 : timeOf(b) < timeOf(a) ? -1 : 0))
    .slice(0, LIMIT);

/** Merges by event id, so an event that arrives both as history and as live is shown once. */
const merge = (shown: SecurityEvent[], incoming: SecurityEvent[]): SecurityEvent[] => {
  const byId = new Map<string, SecurityEvent>();
  for (const event of [...shown, ...incoming]) byId.set(event.id, event);
  return newestFirst([...byId.values()]);
};

const clock = (iso: string): string =>
  new Date(iso).toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit", second: "2-digit" });

const plural = (n: number, one: string, many: string): string => `${n} ${n === 1 ? one : many}`;

/** The decision a `decision` event carries. `details` is untyped, so a shape DecisionDetail can't render gives nothing. */
const decisionOf = (event: SecurityEvent): PolicyDecision | undefined => {
  const decision =
    event.category === "decision" ? (event.details?.decision as PolicyDecision | null | undefined) : undefined;
  return Array.isArray(decision?.matchedRuleIds) ? decision : undefined;
};

const approvalOf = (event: SecurityEvent): { id: string; status: unknown } | undefined => {
  if (event.category !== "approval") return undefined;
  const id = event.details?.approvalId;
  return typeof id === "string" ? { id, status: event.details?.status } : undefined;
};

/** The newest event of each approval whose newest status is pending. `events` is newest first. */
const waitingIds = (events: SecurityEvent[]): Set<string> => {
  const seen = new Set<string>();
  const waiting = new Set<string>();
  for (const event of events) {
    const approval = approvalOf(event);
    if (approval === undefined || seen.has(approval.id)) continue;
    seen.add(approval.id);
    if (approval.status === "pending") waiting.add(event.id);
  }
  return waiting;
};

const outcomeOf = (event: SecurityEvent, waiting: ReadonlySet<string>): Outcome => {
  const decision = decisionOf(event);
  if (decision !== undefined) {
    if (decision.effect === "allow") return decision.approvalId === undefined ? "allowed" : "approved";
    // Deny, and any effect this screen does not know, read as blocked (fail closed).
    return "blocked";
  }
  if (waiting.has(event.id)) return "waiting";
  return event.severity === "info" ? "info" : "warning";
};

const rowsOf = (events: SecurityEvent[]) => {
  const waiting = waitingIds(events);
  return events.map((event) => ({ event, outcome: outcomeOf(event, waiting), decision: decisionOf(event) }));
};

type Announcement = { actions: number; blocked: number; waiting: number; others: number };
const emptyBatch = (): Announcement => ({ actions: 0, blocked: 0, waiting: 0, others: 0 });

/** One spoken line for the events that arrived in one announcement window. */
const spoken = (batch: Announcement): string => {
  const parts: string[] = [];
  if (batch.actions > 0) parts.push(plural(batch.actions, "new action", "new actions"));
  if (batch.blocked > 0) parts.push(`${batch.blocked} blocked`);
  if (batch.waiting > 0) parts.push(`${batch.waiting} waiting for you`);
  if (parts.length === 0) parts.push(plural(batch.others, "new event", "new events"));
  return parts.join(", ");
};

/** Shows what Claude is doing right now. It follows the newest session and never decides anything itself. */
export function LiveLens({ transport }: { transport: Transport }) {
  // Undefined until the first check answers, and null when there is no session.
  const [sessionId, setSessionId] = useState<string | null | undefined>(undefined);
  const [checkError, setCheckError] = useState("");
  const [trackError, setTrackError] = useState("");
  // Bumped by every session change from the stream, so a list read before it is dropped.
  const revision = useRef(0);
  const checkRequest = useRef(0);

  useEffect(() => {
    let live = true;
    let unsubscribe: (() => void) | undefined;
    const check = async (): Promise<void> => {
      const request = ++checkRequest.current;
      const before = revision.current;
      try {
        const sessions = await transport.listSessions({});
        // A session change that arrived while this list was on its way is newer, so the list is dropped.
        if (!live || request !== checkRequest.current || before !== revision.current) return;
        setSessionId(sessions[0]?.id ?? null);
        setCheckError("");
      } catch (err: unknown) {
        if (live && request === checkRequest.current) setCheckError(errorLine(err));
      }
    };
    transport
      .subscribeEvents({}, (event) => {
        if (!live || event.type !== "session_changed") return;
        revision.current += 1;
        // A session that has just started is the one to show. The list check covers everything else.
        if (event.payload.state === "starting" || event.payload.state === "active") setSessionId(event.payload.id);
      })
      .then(
        (off) => {
          if (live) unsubscribe = off;
          else off();
        },
        (err: unknown) => {
          if (live) setTrackError(`${errorLine(err)} ${LIVE_OFF}`);
        },
      );
    void check();
    const poll = setInterval(() => void check(), POLL_MS);
    return () => {
      live = false;
      clearInterval(poll);
      unsubscribe?.();
    };
  }, [transport]);

  return (
    <>
      <p>What Claude is doing in the current session, as SENTINEL recorded it. Nothing here decides anything.</p>
      {checkError !== "" && (
        <p role="alert" className="notice-error">
          {checkError}
        </p>
      )}
      {trackError !== "" && (
        <p role="alert" className="notice-error">
          {trackError}
        </p>
      )}
      {sessionId === undefined ? (
        <p>Loading…</p>
      ) : sessionId === null ? (
        <p>{NO_SESSION}</p>
      ) : (
        // Keyed on the session, so a new session starts with an empty feed and no events from the old one.
        <LiveFeed key={sessionId} transport={transport} sessionId={sessionId} />
      )}
    </>
  );
}

function LiveFeed({ transport, sessionId }: { transport: Transport; sessionId: string }) {
  const [events, setEvents] = useState<SecurityEvent[]>([]);
  // The list as it was when Pause was pressed. Undefined while the list moves.
  const [frozen, setFrozen] = useState<SecurityEvent[] | undefined>(undefined);
  const [loaded, setLoaded] = useState(false);
  const [liveError, setLiveError] = useState("");
  const [historyError, setHistoryError] = useState("");
  const [spokenText, setSpokenText] = useState("");
  // Ids already shown, so an event that arrives twice (as history and as live) is counted once.
  const seen = useRef(new Set<string>());
  const batch = useRef<Announcement>(emptyBatch());
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);

  useEffect(() => () => clearTimeout(timer.current), []);

  // Speaks at most once per ANNOUNCE_MS, with what arrived in that time.
  const queue = (event: SecurityEvent): void => {
    const b = batch.current;
    const decision = decisionOf(event);
    if (decision !== undefined) {
      b.actions += 1;
      if (outcomeOf(event, new Set()) === "blocked") b.blocked += 1;
    } else if (approvalOf(event)?.status === "pending") {
      b.waiting += 1;
    } else {
      b.others += 1;
    }
    if (timer.current === undefined) {
      timer.current = setTimeout(() => {
        setSpokenText(spoken(batch.current));
        batch.current = emptyBatch();
        timer.current = undefined;
      }, ANNOUNCE_MS);
    }
  };

  const receive = (event: SecurityEvent): void => {
    if (seen.current.has(event.id)) return;
    seen.current.add(event.id);
    queue(event);
    setEvents((prev) => merge(prev, [event]));
  };

  const receiveHistory = (items: SecurityEvent[]): void => {
    const fresh = items.filter((event) => !seen.current.has(event.id));
    for (const event of items) seen.current.add(event.id);
    setLoaded(true);
    if (fresh.length > 0) setEvents((prev) => merge(prev, fresh));
  };

  useEffect(() => {
    let active = true;
    let unsubscribe: (() => void) | undefined;
    let poll: ReturnType<typeof setInterval> | undefined;
    const readHistory = async (): Promise<void> => {
      try {
        const page = await transport.getAuditHistory({ sessionId, limit: HISTORY_LIMIT });
        if (!active) return;
        receiveHistory(page.items);
        setHistoryError("");
      } catch (err: unknown) {
        if (active) {
          setLoaded(true);
          setHistoryError(errorLine(err));
        }
      }
    };
    // Subscribed before history is read, so an event that happens in between is not missed.
    transport
      .subscribeEvents({ sessionId }, (event) => {
        if (active && event.type === "security_event" && event.payload.sessionId === sessionId) {
          receive(event.payload);
        }
      })
      .then(
        (off) => {
          if (!active) {
            off();
            return;
          }
          unsubscribe = off;
          void readHistory();
        },
        (err: unknown) => {
          if (!active) return;
          setLiveError(`${errorLine(err)} ${LIVE_OFF}`);
          void readHistory();
          poll = setInterval(() => void readHistory(), POLL_MS);
        },
      );
    return () => {
      active = false;
      unsubscribe?.();
      clearInterval(poll);
    };
  }, [transport, sessionId]);

  // What is on screen: the frozen list while paused, otherwise the live one. Counts use the same list.
  const shown = frozen ?? events;
  const rows = rowsOf(shown);
  const frozenIds = frozen === undefined ? undefined : new Set(frozen.map((event) => event.id));
  const newCount = frozenIds === undefined ? 0 : events.filter((event) => !frozenIds.has(event.id)).length;
  const count = (outcome: Outcome): number => rows.filter((row) => row.outcome === outcome).length;

  return (
    <>
      <div className="toolbar">
        <button type="button" className="button" onClick={() => setFrozen(frozen === undefined ? events : undefined)}>
          {frozen === undefined ? "Pause" : "Resume"}
        </button>
        {newCount > 0 && <span className="muted">{plural(newCount, "new event", "new events")}</span>}
      </div>
      {liveError !== "" && (
        <p role="alert" className="notice-error">
          {liveError}
        </p>
      )}
      {historyError !== "" && (
        <p role="alert" className="notice-error">
          {historyError}
        </p>
      )}
      <output className="notice">{spokenText}</output>
      <table className="audit-table">
        <caption>{`Counts for this session${shown.length >= LIMIT ? ", of the newest 500 events" : ""}.`}</caption>
        <thead>
          <tr>
            <th scope="col">Allowed</th>
            <th scope="col">Blocked</th>
            <th scope="col">Approved by you</th>
            <th scope="col">Waiting for you</th>
          </tr>
        </thead>
        <tbody>
          <tr>
            <td>{count("allowed")}</td>
            <td>{count("blocked")}</td>
            <td>{count("approved")}</td>
            <td>{count("waiting")}</td>
          </tr>
        </tbody>
      </table>
      {!loaded ? (
        <p>Loading…</p>
      ) : rows.length === 0 ? (
        <p>No events yet for this session.</p>
      ) : (
        <table className="audit-table">
          <caption>Events, newest first.</caption>
          <thead>
            <tr>
              <th scope="col">Time</th>
              <th scope="col">Outcome</th>
              <th scope="col">Message</th>
              <th scope="col">Data</th>
            </tr>
          </thead>
          <tbody>
            {rows.map(({ event, outcome, decision }) => (
              <tr key={event.id} className="live-row">
                <td>
                  <time dateTime={event.occurredAt}>{clock(event.occurredAt)}</time>
                </td>
                <td>
                  <span className={OUTCOME_CLASS[outcome]}>{OUTCOME_TEXT[outcome]}</span>
                </td>
                <td>
                  {decision === undefined ? (
                    event.message
                  ) : (
                    <details>
                      <summary>{event.message}</summary>
                      <DecisionDetail decision={decision} />
                    </details>
                  )}
                </td>
                <td>
                  <ProvenanceBadge provenance={event.provenance} />
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </>
  );
}
