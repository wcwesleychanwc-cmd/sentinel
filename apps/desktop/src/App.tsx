import { useEffect, useRef, useState, type ReactNode } from "react";
import type { AppStatus, Transport } from "@sentinel/shared-types";
import { ProvenanceBadge } from "./components/ProvenanceBadge";
import { Approvals, POLL_MS } from "./screens/Approvals";
import { Contracts } from "./screens/Contracts";
import { Evidence } from "./screens/Evidence";
import { Settings } from "./screens/Settings";
import { Status } from "./screens/Status";
import { createTransport, isMockMode } from "./transport";

export const SECTIONS = ["Status", "Contracts", "Approvals", "Evidence", "Settings"] as const;
type Section = (typeof SECTIONS)[number];

type Load = { state: "loading" } | { state: "ready"; status: AppStatus } | { state: "error"; code: string };

const DEMO_TITLE = "SENTINEL (DEMO: mock data)";
const MOCK_BANNER = "Demo mode: mock data. This is not real protection.";

const errorCode = (err: unknown): string =>
  typeof err === "object" && err !== null && "code" in err ? String(err.code) : "internal";

export function App({ transport: injected }: { transport?: Transport }) {
  const [section, setSection] = useState<Section>("Status");
  const [load, setLoad] = useState<Load>({ state: "loading" });
  const [transport, setTransport] = useState<Transport | undefined>(injected);
  // Contracts stays mounted once opened, so an unsaved draft or editor survives a visit to another section.
  const [contractsOpened, setContractsOpened] = useState(false);
  // Requests still open (not past expiresAt), counted outside the Approvals screen. Undefined when unknown.
  const [waiting, setWaiting] = useState<number | undefined>(undefined);
  const pollBusy = useRef(false);
  const headingRef = useRef<HTMLHeadingElement>(null);

  useEffect(() => {
    let active = true;
    (async () => {
      try {
        const resolved = injected ?? (await createTransport());
        if (!active) return;
        setTransport(resolved);
        const status = await resolved.getAppStatus({});
        if (active) setLoad({ state: "ready", status });
      } catch (err: unknown) {
        if (active) setLoad({ state: "error", code: errorCode(err) });
      }
    })();
    return () => {
      active = false;
    };
  }, [injected]);

  const status = load.state === "ready" ? load.status : undefined;
  const showMock = isMockMode() || (status !== undefined && status.provenance !== "real");

  useEffect(() => {
    document.title = showMock ? DEMO_TITLE : "SENTINEL";
  }, [showMock]);

  // The Approvals screen polls for itself, so the count is only needed for the other sections.
  useEffect(() => {
    if (transport === undefined || section === "Approvals") return;
    let active = true;
    const check = async (): Promise<void> => {
      // One request at a time, including one left over from the previous section.
      if (pollBusy.current) return;
      pollBusy.current = true;
      try {
        const pending = await transport.listApprovals({ status: "pending" });
        const now = Date.now();
        if (active) setWaiting(pending.filter((approval) => Date.parse(approval.expiresAt) > now).length);
      } catch {
        // A failed poll shows no count, never the last one.
        if (active) setWaiting(undefined);
      } finally {
        pollBusy.current = false;
      }
    };
    void check();
    const id = setInterval(() => void check(), POLL_MS);
    return () => {
      active = false;
      clearInterval(id);
    };
  }, [transport, section]);

  const select = (name: Section) => {
    if (name === "Contracts") setContractsOpened(true);
    setSection(name);
    headingRef.current?.focus();
  };

  // The Approvals screen lists requests itself, so the count is hidden there rather than shown stale.
  const waitingCount = section === "Approvals" ? undefined : waiting;
  const waitingText =
    waitingCount === undefined || waitingCount === 0
      ? ""
      : waitingCount === 1
        ? "1 action is waiting for your approval."
        : `${waitingCount} actions are waiting for your approval.`;

  // Sections that need the backend wait for it, and show why when it is not available.
  const connected = (node: (t: Transport) => ReactNode): ReactNode =>
    transport !== undefined ? node(transport) : load.state === "error" ? <p>Error: {load.code}</p> : <p>Loading…</p>;

  return (
    <div className="shell">
      <a className="skip-link" href="#main">
        Skip to main content
      </a>
      {showMock && (
        <output className="mock-banner">
          {MOCK_BANNER}
        </output>
      )}
      <header className="app-header">
        <span className="app-name">SENTINEL</span>
        {load.state === "loading" && <span className="muted">Loading…</span>}
        {load.state === "error" && <p role="alert">Error: {load.code}</p>}
        {status !== undefined && (
          <>
            <ProvenanceBadge provenance={status.provenance} />
            <span className="muted">
              Backend {status.backendVersion}, platform {status.platform}
            </span>
          </>
        )}
      </header>
      <div className="body">
        <nav aria-label="Sections">
          <ul className="nav-list">
            {SECTIONS.map((name) => (
              <li key={name}>
                <button
                  type="button"
                  aria-current={name === section ? "page" : undefined}
                  onClick={() => select(name)}
                >
                  {name === "Approvals" && waitingCount !== undefined ? `Approvals (${waitingCount})` : name}
                </button>
              </li>
            ))}
          </ul>
        </nav>
        <main id="main" tabIndex={-1}>
          <div className={waitingText === "" ? undefined : "approval-banner"}>
            <output>{waitingText}</output>
            {waitingText !== "" && (
              <button type="button" className="button" onClick={() => select("Approvals")}>
                Review
              </button>
            )}
          </div>
          <h1 ref={headingRef} tabIndex={-1}>
            {section}
          </h1>
          {section === "Status" &&
            (status !== undefined ? (
              <Status status={status} waiting={waiting} />
            ) : (
              <p>{load.state === "error" ? `Error: ${load.code}` : "Loading…"}</p>
            ))}
          {contractsOpened && (
            <div hidden={section !== "Contracts"}>
              {connected((t) => (
                <Contracts transport={t} visible={section === "Contracts"} />
              ))}
            </div>
          )}
          {section === "Approvals" && connected((t) => <Approvals transport={t} />)}
          {section === "Evidence" && connected((t) => <Evidence transport={t} />)}
          {section === "Settings" && connected((t) => <Settings transport={t} />)}
        </main>
      </div>
    </div>
  );
}
