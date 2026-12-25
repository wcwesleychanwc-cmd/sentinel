import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import type { AppStatus, OutsideContentLock, Transport } from "@sentinel/shared-types";
import { CommandPalette } from "./components/CommandPalette";
import { ConfirmControl } from "./components/ConfirmControl";
import { errorLine } from "./components/errorLine";
import { Icon } from "./components/Icon";
import { ProvenanceBadge } from "./components/ProvenanceBadge";
import { Approvals, POLL_MS } from "./screens/Approvals";
import { Contracts } from "./screens/Contracts";
import { Evidence } from "./screens/Evidence";
import { LiveLens } from "./screens/LiveLens";
import { SafetyDrill } from "./screens/SafetyDrill";
import { Sessions } from "./screens/Sessions";
import { Settings } from "./screens/Settings";
import { Status } from "./screens/Status";
import { setTheme, THEME_TEXT, THEMES, useTheme } from "./theme";
import { createTransport, isMockMode } from "./transport";

export const SECTIONS = [
  "Status",
  "Contracts",
  "Sessions",
  "Live Lens",
  "Safety drill",
  "Approvals",
  "Evidence",
  "Settings",
] as const;
type Section = (typeof SECTIONS)[number];

type Load = { state: "loading" } | { state: "ready"; status: AppStatus } | { state: "error"; code: string };

const DEMO_TITLE = "SENTINEL (DEMO: mock data)";
// ⌘ on a Mac, Ctrl elsewhere. Both keys work on every system; this is only the label.
const PALETTE_KEY = /Mac/.test(navigator.platform) ? "⌘ K" : "Ctrl K";
const MOCK_BANNER = "Demo mode: mock data. This is not real protection.";

const errorCode = (err: unknown): string =>
  typeof err === "object" && err !== null && "code" in err ? String(err.code) : "internal";

export function App({ transport: injected }: { transport?: Transport }) {
  const [section, setSection] = useState<Section>("Status");
  const [load, setLoad] = useState<Load>({ state: "loading" });
  const [transport, setTransport] = useState<Transport | undefined>(injected);
  // Contracts stays mounted once opened, so an unsaved draft or editor survives a visit to another section.
  const [contractsOpened, setContractsOpened] = useState(false);
  const [folderRevision, setFolderRevision] = useState(0);
  const [simulated, setSimulated] = useState(false);
  const [hasFolder, setHasFolder] = useState<boolean>();
  // Requests still open (not past expiresAt), counted outside the Approvals screen. Undefined when unknown.
  const [waiting, setWaiting] = useState<number | undefined>(undefined);
  // True while the last check failed, so a missing count or banner is never read as "nothing is waiting".
  const [waitingFailed, setWaitingFailed] = useState(false);
  const [lockFailed, setLockFailed] = useState(false);
  const pollBusy = useRef(false);
  // The outside-content lock, checked on every section. Undefined until one check succeeds.
  const [lock, setLock] = useState<OutsideContentLock | undefined>(undefined);
  const [lockError, setLockError] = useState("");
  const [clearing, setClearing] = useState(false);
  const lockBusy = useRef(false);
  // Bumped by a successful clear, so a check that started before it cannot bring the banner back.
  const lockRevision = useRef(0);
  const folderChanged = () => {
    setSimulated(false);
    setHasFolder(true);
    setFolderRevision(n => n + 1);
    setLock(undefined);
    setLockError("");
    setWaiting(undefined);
    lockRevision.current += 1;
  };
  const headingRef = useRef<HTMLHeadingElement>(null);
  const [paletteOpen, setPaletteOpen] = useState(false);
  const theme = useTheme();
  const nextTheme = THEMES[(THEMES.indexOf(theme) + 1) % THEMES.length];

  useEffect(() => {
    let active = true;
    (async () => {
      try {
        const resolved = injected ?? (await createTransport());
        if (!active) return;
        setTransport(resolved);
        void resolved.getWorkspace?.({}).then(
          (workspace) => {
            if (!active) return;
            setHasFolder(workspace.workspaceRoot !== undefined);
            setSimulated(workspace.provenance === "simulated");
          },
          () => { if (active) setHasFolder(undefined); },
        );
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
    if (transport === undefined || hasFolder === false || section === "Approvals") return;
    let active = true;
    const check = async (): Promise<void> => {
      // One request at a time, including one left over from the previous section.
      if (pollBusy.current) return;
      pollBusy.current = true;
      try {
        const pending = await transport.listApprovals({ status: "pending" });
        const now = Date.now();
        if (!active) return;
        setWaiting(pending.filter((approval) => Date.parse(approval.expiresAt) > now).length);
        setWaitingFailed(false);
      } catch {
        // A failed poll shows no count, never the last one.
        if (!active) return;
        setWaiting(undefined);
        setWaitingFailed(true);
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
  }, [transport, section, hasFolder, folderRevision]);

  // Its own effect and busy flag, so a failed check here never affects the approvals count, and it runs on every section.
  useEffect(() => {
    if (transport === undefined || hasFolder === false) return;
    let active = true;
    const check = async (): Promise<void> => {
      if (lockBusy.current) return;
      lockBusy.current = true;
      const revision = lockRevision.current;
      try {
        const next = await transport.getOutsideContentLock({});
        if (!active) return;
        setLockFailed(false);
        if (revision === lockRevision.current) setLock(next);
      } catch {
        // A failed check keeps what was shown, so a lock is never hidden because a check failed.
        if (active) setLockFailed(true);
      } finally {
        lockBusy.current = false;
      }
    };
    void check();
    const id = setInterval(() => void check(), POLL_MS);
    return () => {
      active = false;
      clearInterval(id);
    };
  }, [transport, hasFolder, folderRevision]);

  const clearLock = async (current: Transport): Promise<void> => {
    setClearing(true);
    setLockError("");
    try {
      const next = await current.clearOutsideContentLock({ userConfirmed: true });
      lockRevision.current += 1;
      setLock(next);
    } catch (err: unknown) {
      setLockError(errorLine(err));
    } finally {
      setClearing(false);
    }
  };

  // Clearing removes the button that had focus, so focus goes to the page heading.
  const wasClearing = useRef(false);
  useEffect(() => {
    if (wasClearing.current && !clearing && lock?.locked === false) headingRef.current?.focus();
    wasClearing.current = clearing;
  }, [clearing, lock]);

  // A new screen starts at its top. The banners above the heading must not be left scrolled out of view.
  const select = useCallback((name: Section): void => {
    if (name === "Contracts") setContractsOpened(true);
    setSection(name);
    headingRef.current?.focus({ preventScroll: true });
    document.documentElement.scrollTop = 0;
  }, []);

  // The palette holds focus while it is open, so the heading takes it only after the palette has closed.
  const focusAfterPalette = useRef(false);
  useEffect(() => {
    if (paletteOpen || !focusAfterPalette.current) return;
    focusAfterPalette.current = false;
    headingRef.current?.focus({ preventScroll: true });
  }, [paletteOpen]);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent): void => {
      // A dialog keeps every key, so a shortcut never changes the screen behind a question.
      if (event.defaultPrevented || document.querySelector('[role="alertdialog"], [role="dialog"]') !== null) return;
      if ((event.ctrlKey || event.metaKey) && !event.altKey && !event.shiftKey && event.key.toLowerCase() === "k") {
        event.preventDefault();
        setPaletteOpen(true);
        return;
      }
      // Alt+digit types a character on some keyboards, so a text field keeps it. `code` is the key itself.
      const typing = event.target instanceof Element && event.target.closest("input, textarea, select") !== null;
      const name = SECTIONS[Number(/^Digit([1-9])$/.exec(event.code)?.[1]) - 1];
      if (!event.altKey || event.ctrlKey || event.metaKey || event.shiftKey || typing || name === undefined) return;
      event.preventDefault();
      select(name);
    };
    document.addEventListener("keydown", onKeyDown);
    return () => document.removeEventListener("keydown", onKeyDown);
  }, [select]);

  // The Approvals screen lists requests itself, so the count is hidden there rather than shown stale.
  const waitingCount = section === "Approvals" ? undefined : waiting;
  const waitingText =
    waitingCount === undefined || waitingCount === 0
      ? ""
      : waitingCount === 1
        ? "1 action is waiting for your approval."
        : `${waitingCount} actions are waiting for your approval.`;

  const lockText =
    lock?.locked === true
      ? `Claude read outside content${lock.source ? ` (${lock.source})` : ""}. Running commands and contacting new sites now needs your OK.`
      : "";
  // The Approvals screen shows its own error, so there only the lock check is reported here.
  const checkFailedText =
    hasFolder !== false && (lockFailed || (section !== "Approvals" && waitingFailed))
      ? "Could not check for waiting approvals or outside content. Trying again every few seconds."
      : "";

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
        <span className="app-name">
          <Icon name="shield" />
          SENTINEL
        </span>
        {load.state === "loading" && <span className="muted">Loading…</span>}
        {load.state === "error" && <p role="alert">Error: {load.code}</p>}
        {status !== undefined && <ProvenanceBadge provenance={simulated && status.provenance === "real" ? "simulated" : status.provenance} />}
        <div className="header-actions">
          <button type="button" className="button palette-trigger" onClick={() => setPaletteOpen(true)}>
            <Icon name="search" />
            Go to… <kbd>{PALETTE_KEY}</kbd>
          </button>
          <button
            type="button"
            className="icon-button"
            aria-label={`Theme: ${THEME_TEXT[theme]}. Change to ${THEME_TEXT[nextTheme]}`}
            title={`Theme: ${THEME_TEXT[theme]}`}
            onClick={() => setTheme(nextTheme)}
          >
            <Icon name={theme} />
          </button>
        </div>
      </header>
      <CommandPalette
        sections={SECTIONS}
        isOpen={paletteOpen}
        onOpenChange={setPaletteOpen}
        onSection={(name) => {
          focusAfterPalette.current = true;
          select(name);
        }}
      />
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
                  <Icon name={name} />
                  {name}
                  {name === "Approvals" && waitingCount !== undefined && (
                    <>
                      {" "}
                      <span className={waitingCount > 0 ? "nav-count nav-count-waiting" : "nav-count"}>({waitingCount})</span>
                    </>
                  )}
                </button>
              </li>
            ))}
          </ul>
        </nav>
        <main id="main" tabIndex={-1}>
          {/* The text elements below stay mounted, so a screen reader announces the text when it appears. */}
          <output className="check-failed">{checkFailedText}</output>
          <div className={lockText === "" ? undefined : "approval-banner lock-banner"}>
            <output>{lockText}</output>
            {transport !== undefined && lock?.locked === true && (
              <>
                <ProvenanceBadge provenance={lock.provenance} />
                <ConfirmControl
                  label="Clear…"
                  busyLabel="Clearing…"
                  title="Clear the outside-content lock?"
                  consequence="Web pages can hide instructions meant to trick Claude. Clear this only if you trust what it read, or after you started a new Claude session."
                  confirmLabel="Clear"
                  busy={clearing}
                  danger
                  onConfirm={() => clearLock(transport)}
                />
                {lockError !== "" && (
                  <p role="alert" className="notice-error">
                    {lockError}
                  </p>
                )}
              </>
            )}
          </div>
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
              <Status
                status={status}
                transport={transport}
                onNavigate={select}
                hasFolder={hasFolder}
                simulated={simulated}
              />
            ) : (
              <p>{load.state === "error" ? `Error: ${load.code}` : "Loading…"}</p>
            ))}
          {contractsOpened && (
            <div hidden={section !== "Contracts"}>
              {connected((t) => (
                <Contracts key={folderRevision} transport={t} visible={section === "Contracts"} />
              ))}
            </div>
          )}
          {section === "Sessions" &&
            connected((t) => <Sessions transport={t} onFolderChanged={folderChanged} onOpenContracts={() => select("Contracts")} />)}
          {section === "Live Lens" && connected((t) => <LiveLens transport={t} />)}
          {section === "Safety drill" && connected((t) => <SafetyDrill transport={t} />)}
          {section === "Approvals" && connected((t) => <Approvals transport={t} above={lockText + lockError + checkFailedText} />)}
          {section === "Evidence" && connected((t) => <Evidence transport={t} />)}
          {section === "Settings" && connected((t) => <Settings transport={t} />)}
        </main>
      </div>
    </div>
  );
}
