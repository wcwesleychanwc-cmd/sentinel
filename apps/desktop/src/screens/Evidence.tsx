import { useEffect, useId, useState } from "react";
import type { EventCategory, EvidenceReport, ReportFormat, SecurityEvent, Severity, Transport } from "@sentinel/shared-types";
import { CopyButton } from "../components/CopyButton";
import { DecisionDetail } from "../components/DecisionDetail";
import { decisionOf } from "../components/decisionOf";
import { errorLine } from "../components/errorLine";
import { ProvenanceBadge } from "../components/ProvenanceBadge";
import { Time } from "../components/Time";
import { useReturnFocus } from "../components/useReturnFocus";

const CATEGORIES: EventCategory[] = [
  "session",
  "contract",
  "decision",
  "approval",
  "enforcement",
  "integration",
  "local_model",
  "system",
];
const SEVERITIES: Severity[] = ["info", "warning", "error"];

type History =
  | { state: "loading" }
  | { state: "error"; text: string }
  | { state: "ready"; items: SecurityEvent[]; nextCursor: string | null };

export function Evidence({ transport }: { transport: Transport }) {
  return (
    <>
      <AuditHistory transport={transport} />
      <EvidenceExport transport={transport} />
    </>
  );
}

/** One event. Its decision, if it has one, opens in a row of its own that uses the whole width of the table. */
function EventRows({ event }: { event: SecurityEvent }) {
  const [open, setOpen] = useState(false);
  const detailId = useId();
  const decision = decisionOf(event);
  return (
    <>
      <tr>
        <td>
          <Time value={event.occurredAt} utc />
        </td>
        <td>
          <ProvenanceBadge provenance={event.provenance} />
        </td>
        <td>{event.category}</td>
        <td className={`severity-${event.severity}`}>{event.severity}</td>
        <td>
          {decision === undefined ? (
            event.message
          ) : (
            <button
              type="button"
              className="disclosure"
              aria-expanded={open}
              aria-controls={detailId}
              onClick={() => setOpen((value) => !value)}
            >
              {event.message}
            </button>
          )}
        </td>
        <td className="audit-session">
          {event.sessionId === undefined ? (
            "None"
          ) : (
            <>
              <code>{event.sessionId}</code>
              <CopyButton value={event.sessionId} what="session id" />
            </>
          )}
        </td>
      </tr>
      {decision !== undefined && (
        <tr id={detailId} className="audit-detail" hidden={!open}>
          <td colSpan={6}>
            <DecisionDetail decision={decision} />
          </td>
        </tr>
      )}
    </>
  );
}

// Events are shown in the backend's order, with its redacted message as-is.
function AuditHistory({ transport }: { transport: Transport }) {
  const [history, setHistory] = useState<History>({ state: "loading" });
  const [loadingMore, setLoadingMore] = useState(false);
  const [moreError, setMoreError] = useState("");
  // Bumped by Refresh to read the first page again.
  const [reloads, setReloads] = useState(0);
  const [search, setSearch] = useState("");
  const [category, setCategory] = useState("");
  const [severity, setSeverity] = useState("");
  const moreRef = useReturnFocus<HTMLButtonElement>(loadingMore);

  useEffect(() => {
    let active = true;
    transport.getAuditHistory({}).then(
      (page) => {
        if (active) setHistory({ state: "ready", items: page.items, nextCursor: page.nextCursor });
      },
      (err: unknown) => {
        if (active) setHistory({ state: "error", text: errorLine(err) });
      },
    );
    return () => {
      active = false;
    };
  }, [transport, reloads]);

  // A failed page keeps the rows already shown and the old cursor, so "Load more" can be retried.
  const loadMore = async (items: SecurityEvent[], cursor: string): Promise<void> => {
    setLoadingMore(true);
    setMoreError("");
    try {
      const page = await transport.getAuditHistory({ cursor });
      // A Refresh that finished in the meantime wins: its newer list is not overwritten by this older page.
      setHistory((prev) =>
        prev.state === "ready" && prev.items === items
          ? { state: "ready", items: [...items, ...page.items], nextCursor: page.nextCursor }
          : prev,
      );
    } catch (err: unknown) {
      setMoreError(errorLine(err));
    } finally {
      setLoadingMore(false);
    }
  };

  const items = history.state === "ready" ? history.items : [];
  const wanted = search.trim().toLowerCase();
  const shown = items.filter(
    (event) =>
      (category === "" || event.category === category) &&
      (severity === "" || event.severity === severity) &&
      `${event.message} ${event.sessionId ?? ""}`.toLowerCase().includes(wanted),
  );
  const filtered = wanted !== "" || category !== "" || severity !== "";

  return (
    <section aria-labelledby="audit-heading">
      <h2 id="audit-heading">Audit history</h2>
      <div className="toolbar">
        <button type="button" className="button" onClick={() => setReloads((n) => n + 1)}>
          Refresh
        </button>
        <input
          type="search"
          aria-label="Search messages and sessions"
          placeholder="Search messages and sessions"
          value={search}
          onChange={(e) => setSearch(e.target.value)}
        />
        <select aria-label="Category" value={category} onChange={(e) => setCategory(e.target.value)}>
          <option value="">All categories</option>
          {CATEGORIES.map((value) => (
            <option key={value}>{value}</option>
          ))}
        </select>
        <select aria-label="Severity" value={severity} onChange={(e) => setSeverity(e.target.value)}>
          <option value="">All severities</option>
          {SEVERITIES.map((value) => (
            <option key={value}>{value}</option>
          ))}
        </select>
        {filtered && (
          <button
            type="button"
            className="button button-quiet"
            onClick={() => {
              setSearch("");
              setCategory("");
              setSeverity("");
            }}
          >
            Clear filters
          </button>
        )}
      </div>
      {/* Stays mounted, so a screen reader hears each new count. Filters only cover events already loaded. */}
      <p className="hint" aria-live="polite">
        {filtered && history.state === "ready"
          ? `Showing ${shown.length} of ${items.length} loaded events.${history.nextCursor === null ? "" : " Load more to search older ones."}`
          : ""}
      </p>
      {history.state === "loading" && <p>Loading…</p>}
      {history.state === "error" && <p role="alert">{history.text}</p>}
      {history.state === "ready" && history.items.length === 0 && <p>No events recorded.</p>}
      {shown.length > 0 && (
        // Scrolls sideways on its own at narrow widths, so the page does not. Focusable, so a keyboard user can scroll it.
        // oxlint-disable-next-line jsx-a11y/no-noninteractive-tabindex
        <section className="table-scroll" aria-label="Audit events" tabIndex={0}>
          <table className="audit-table">
            <thead>
              <tr>
                <th scope="col">Time</th>
                <th scope="col">Data</th>
                <th scope="col">Category</th>
                <th scope="col">Severity</th>
                <th scope="col">Message</th>
                <th scope="col">Session</th>
              </tr>
            </thead>
            <tbody>
              {shown.map((event) => (
                <EventRows key={event.id} event={event} />
              ))}
            </tbody>
          </table>
        </section>
      )}
      {history.state === "ready" && history.nextCursor !== null && (
        <button
          type="button"
          className="button"
          ref={moreRef}
          disabled={loadingMore}
          onClick={() => void loadMore(history.items, history.nextCursor ?? "")}
        >
          {loadingMore ? "Loading…" : "Load more"}
        </button>
      )}
      {moreError !== "" && <p role="alert">{moreError}</p>}
    </section>
  );
}

type Export =
  | { state: "idle" }
  | { state: "exporting" }
  | { state: "error"; text: string }
  | { state: "done"; report: EvidenceReport };

function EvidenceExport({ transport }: { transport: Transport }) {
  const [format, setFormat] = useState<ReportFormat>("markdown");
  const [result, setResult] = useState<Export>({ state: "idle" });
  const exporting = result.state === "exporting";
  const exportRef = useReturnFocus<HTMLButtonElement>(exporting);

  const exportReport = async (): Promise<void> => {
    setResult({ state: "exporting" });
    try {
      const report = await transport.exportEvidenceReport({ format });
      // Fail closed: a report that is not redacted is never shown as a finished export.
      setResult(
        report.redacted === true
          ? { state: "done", report }
          : { state: "error", text: "Error: internal: The report is not redacted, so it is refused." },
      );
    } catch (err: unknown) {
      setResult({ state: "error", text: errorLine(err) });
    }
  };

  return (
    <section aria-labelledby="export-heading">
      <h2 id="export-heading">Evidence report</h2>
      <p>Covers every session in the audit log. The backend redacts secrets and prompts.</p>
      <fieldset className="choices">
        <legend>Format</legend>
        {(["markdown", "json"] as const).map((value) => (
          <label key={value}>
            <input
              type="radio"
              name="report-format"
              value={value}
              checked={format === value}
              onChange={() => setFormat(value)}
            />
            {value === "markdown" ? "Markdown" : "JSON"}
          </label>
        ))}
      </fieldset>
      <button type="button" className="button" ref={exportRef} disabled={exporting} onClick={() => void exportReport()}>
        {exporting ? "Exporting…" : "Export evidence report"}
      </button>
      {result.state === "error" && <p role="alert">{result.text}</p>}
      {result.state === "done" && <ReportView report={result.report} />}
    </section>
  );
}

function ReportView({ report }: { report: EvidenceReport }) {
  const { summary } = report;
  return (
    <output className="report">
      <p>
        <ProvenanceBadge provenance={report.provenance} /> Report {report.id}, generated{" "}
        <Time value={report.generatedAt} utc />, format {report.format}.
      </p>
      <div className="row">
        <p>{report.outputPath !== undefined ? `Written to ${report.outputPath}` : "No file was written."}</p>
        {report.outputPath !== undefined && <CopyButton value={report.outputPath} what="report path" />}
      </div>
      <p className="hint">These counts describe policy decisions. An allowed command can still fail or be blocked by the operating system.</p>
      <dl className="report-counts">
        <dt>Decisions</dt>
        <dd>{summary.decisionsTotal}</dd>
        <dt>Allowed</dt>
        <dd>{summary.allowed}</dd>
        <dt>Denied</dt>
        <dd>{summary.denied}</dd>
        <dt>Needed approval</dt>
        <dd>{summary.requireApproval}</dd>
        <dt>Approvals expired</dt>
        <dd>{summary.approvalsExpired}</dd>
        <dt>Events</dt>
        <dd>{summary.eventsTotal}</dd>
      </dl>
      <h3>Limitations</h3>
      {report.limitations.length === 0 ? (
        <p>None listed.</p>
      ) : (
        <ul>
          {report.limitations.map((line) => (
            <li key={line}>{line}</li>
          ))}
        </ul>
      )}
    </output>
  );
}
