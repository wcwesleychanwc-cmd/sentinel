import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import type { EnforcementStatus, ProtectedSession, SecurityContract, SessionState, Transport } from "@sentinel/shared-types";
import { ConfirmControl } from "../components/ConfirmControl";
import { errorLine } from "../components/errorLine";
import { EXACT_TEXT } from "../components/exactText";
import { plural } from "../components/plural";
import { ProvenanceBadge } from "../components/ProvenanceBadge";
import { Time } from "../components/Time";
import { useReturnFocus } from "../components/useReturnFocus";
import { allowsAnything } from "../contracts/allows";
import { POLL_MS } from "./Approvals";

const STATE_TEXT: Record<SessionState, string> = {
  created: "Not started",
  starting: "Starting…",
  active: "Running",
  stopping: "Stopping…",
  stopped: "Stopped",
  failed: "Failed",
};
const PROTECTION_TEXT: Record<EnforcementStatus, string> = {
  enforced: "Enforced by your operating system",
  advisory: "Not verified on this computer",
  unsupported: "Not supported on this computer",
};
const SIMULATED_TEXT = "Simulated: Claude was started outside SENTINEL, so only the hook checks it.";
// A session the backend has not started, or has ended. Any other state, including one it adds later, counts as open.
const ENDED: ReadonlySet<string> = new Set<SessionState>(["created", "stopped", "failed"]);
const EARLIER_LIMIT = 10;
const NOT_RECORDED = "Not recorded";
const LIVE_OFF = "Live updates are off. Checking every few seconds.";
const FOLDER_HINT =
  "Paste the full path of a folder, such as /Users/you/my-project. Claude works in this folder, within what your contract allows.";
const FOLDER_CONSEQUENCE =
  "Your current contract is for the old folder. Changing folders starts over with a contract that allows nothing.";
const START_HINT = "Opens Claude in a Terminal window, inside limits built from your contract.";
const STOP_CONSEQUENCE = "Claude and any programs it started are closed. Work already saved stays.";
const NO_CONTRACT = "You have no active contract. Create one on the Contracts screen first.";
const NO_RULES =
  "This contract allows nothing yet, so Claude can't do anything. Create one on the Contracts screen first.";

const isKnownState = (state: string): state is SessionState => Object.hasOwn(STATE_TEXT, state);
const stateText = (state: string): string => (isKnownState(state) ? STATE_TEXT[state] : "Unknown state");
const isOpen = (session: ProtectedSession | undefined): boolean => session !== undefined && !ENDED.has(session.state);

/** Only a real enforced session is described as enforced. Simulated sessions say what really checks them. Unknown levels read as unsupported. */
const protectionText = (session: ProtectedSession): string => {
  if (session.provenance === "simulated") return SIMULATED_TEXT;
  return Object.hasOwn(PROTECTION_TEXT, session.enforcementLevel)
    ? PROTECTION_TEXT[session.enforcementLevel]
    : PROTECTION_TEXT.unsupported;
};

const when = (iso: string | undefined): ReactNode =>
  iso === undefined ? NOT_RECORDED : <Time value={iso} />;

function SessionCard({ session }: { session: ProtectedSession }) {
  return (
    <div className="contract">
      <p className="contract-meta">
        <span className="status">{stateText(session.state)}</span>{" "}
        <ProvenanceBadge provenance={session.provenance} />
      </p>
      {session.state === "failed" && <p className="notice-error">{session.error?.message ?? "The session failed."}</p>}
      <dl className="decision">
        <dt>Folder</dt>
        <dd>
          <code>{session.workspaceRoot}</code>
        </dd>
        <dt>Started</dt>
        <dd>{when(session.startedAt)}</dd>
        <dt>Stopped</dt>
        <dd>{when(session.stoppedAt)}</dd>
        <dt>Protection</dt>
        <dd>{protectionText(session)}</dd>
      </dl>
    </div>
  );
}

type Busy = "browse" | "folder" | "start" | "stop";

/** Sets the folder, starts and stops the session, and shows the sessions the backend lists. The backend decides every change. */
export function Sessions({ transport, onOpenContracts, onFolderChanged }: { transport: Transport; onFolderChanged?: () => void; onOpenContracts: () => void }) {
  const [root, setRoot] = useState<string | undefined>(undefined);
  // The folder as typed. It starts as the folder the backend reports.
  const [draft, setDraft] = useState("");
  const [setupLoaded, setSetupLoaded] = useState(false);
  const [setupError, setSetupError] = useState("");
  // Bumped after a folder is set, so the folder and contract are read again.
  const [folderRevision, setFolderRevision] = useState(0);
  const [contract, setContract] = useState<SecurityContract | undefined>(undefined);
  const [folderSaved, setFolderSaved] = useState(false);
  const [sessions, setSessions] = useState<ProtectedSession[]>([]);
  const [sessionsLoaded, setSessionsLoaded] = useState(false);
  const [checkError, setCheckError] = useState("");
  const [liveError, setLiveError] = useState("");
  const [busy, setBusy] = useState<Busy | undefined>(undefined);
  const [alert, setAlert] = useState("");
  const mounted = useRef(false);
  // Bumped by every session state that comes from an event or an action, so a list read before it is dropped.
  const revision = useRef(0);
  // The newest list request. An older answer never overwrites a newer one.
  const listRequest = useRef(0);
  const startRef = useReturnFocus<HTMLButtonElement>(busy === "start");

  const current = sessions[0];
  const open = isOpen(current);
  const typed = draft.trim();
  const unchanged = root !== undefined && typed === root;
  const hasRules = (contract?.rules.length ?? 0) > 0;
  const allows = contract !== undefined && allowsAnything(contract);
  const folderDisabled = busy !== undefined || open;
  const earlier = sessions.slice(1, EARLIER_LIMIT + 1);

  // A session that comes from an event or an action is the newest state, so it is kept over any older list.
  const applySession = useCallback((next: ProtectedSession): void => {
    revision.current += 1;
    setSessionsLoaded(true);
    setSessions((prev) =>
      prev.some((s) => s.id === next.id) ? prev.map((s) => (s.id === next.id ? next : s)) : [next, ...prev],
    );
  }, []);

  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);

  useEffect(() => {
    let active = true;
    const loadSetup = async (): Promise<void> => {
      try {
        const workspace = await transport.getWorkspace({});
        const found = workspace.workspaceRoot === undefined ? [] : await transport.listContracts({ status: "active" });
        if (!active) return;
        setRoot(workspace.workspaceRoot);
        setDraft(workspace.workspaceRoot ?? "");
        setContract(found.find((c) => c.status === "active"));
        setSetupLoaded(true);
        setSetupError("");
      } catch (err: unknown) {
        if (active) setSetupError(errorLine(err));
      }
    };
    void loadSetup();
    return () => {
      active = false;
    };
  }, [transport, folderRevision]);

  useEffect(() => {
    let active = true;
    const check = async (): Promise<void> => {
      const request = ++listRequest.current;
      const before = revision.current;
      try {
        const list = await transport.listSessions({});
        if (!active || request !== listRequest.current || before !== revision.current) return;
        setSessions(list);
        setSessionsLoaded(true);
        setCheckError("");
      } catch (err: unknown) {
        if (active && request === listRequest.current) {
          setCheckError(`${errorLine(err)} The session shown may be old.`);
        }
      }
    };
    void check();
    const poll = setInterval(() => void check(), POLL_MS);
    return () => {
      active = false;
      clearInterval(poll);
    };
  }, [transport]);

  useEffect(() => {
    let live = true;
    let unsubscribe: (() => void) | undefined;
    transport
      .subscribeEvents({}, (event) => {
        if (live && event.type === "session_changed") applySession(event.payload);
      })
      .then(
        (off) => {
          if (live) unsubscribe = off;
          else off();
        },
        (err: unknown) => {
          if (live) setLiveError(`${errorLine(err)} ${LIVE_OFF}`);
        },
      );
    return () => {
      live = false;
      unsubscribe?.();
    };
  }, [transport, applySession]);

  const browse = async () => {
    setBusy("browse");
    setAlert("");
    try {
      const { invoke } = await import("@tauri-apps/api/core");
      const folder = await invoke<string | null>("choose_folder");
      if (mounted.current && folder) setDraft(folder);
    } catch {
      if (mounted.current) setAlert("Could not open the folder picker. Paste the full path instead.");
    } finally {
      if (mounted.current) setBusy(undefined);
    }
  };

  const useFolder = async (path: string): Promise<void> => {
    setBusy("folder");
    setAlert("");
    setFolderSaved(false);
    try {
      await transport.setWorkspace({ workspaceRoot: path });
      onFolderChanged?.();
      if (!mounted.current) return;
      setFolderSaved(true);
      setFolderRevision((n) => n + 1);
    } catch (err: unknown) {
      if (mounted.current) setAlert(errorLine(err));
    } finally {
      if (mounted.current) setBusy(undefined);
    }
  };

  const start = async (): Promise<void> => {
    if (contract === undefined || root === undefined) return;
    setBusy("start");
    setAlert("");
    try {
      const session = await transport.startSession({
        agentId: contract.agentId,
        contractId: contract.id,
        workspaceRoot: root,
      });
      if (mounted.current) applySession(session);
    } catch (err: unknown) {
      if (mounted.current) setAlert(errorLine(err));
    } finally {
      if (mounted.current) setBusy(undefined);
    }
  };

  const stop = async (session: ProtectedSession): Promise<void> => {
    setBusy("stop");
    setAlert("");
    try {
      const next = await transport.stopSession({ sessionId: session.id });
      if (mounted.current) applySession(next);
    } catch (err: unknown) {
      if (mounted.current) setAlert(errorLine(err));
    } finally {
      if (mounted.current) setBusy(undefined);
    }
  };

  // The first reason the Start button is off, in the order the user can fix them.
  const startBlock = (): string | undefined => {
    if (!setupLoaded) return setupError === "" ? "Loading…" : "Start is off until the folder and contract can be read.";
    if (root === undefined) return "Choose a folder first.";
    if (contract === undefined) return NO_CONTRACT;
    if (!allows) return NO_RULES;
    if (current !== undefined && isOpen(current)) {
      return isKnownState(current.state)
        ? "A session is already open. Wait until it has stopped."
        : "The current session has an unknown state, so a new one can't start.";
    }
    return undefined;
  };
  const reason = startBlock();

  return (
    <div className="stack">
      {alert !== "" && (
        <p role="alert" className="notice-error">
          {alert}
        </p>
      )}

      <section className="card" aria-labelledby="folder-heading">
        <h2 id="folder-heading">Folder</h2>
        <div className="field">
          <label htmlFor="folder-input">Folder Claude works in</label>
          <input
            id="folder-input"
            type="text"
            {...EXACT_TEXT}
            value={draft}
            disabled={folderDisabled}
            aria-describedby="folder-hint"
            onChange={(event) => setDraft(event.target.value)}
          />
        </div>
        <p id="folder-hint" className="hint">
          {FOLDER_HINT}
        </p>
        {open && <p className="hint">Stop the session before you change folders.</p>}
        <div className="toolbar">
          {"__TAURI_INTERNALS__" in window && /Mac/.test(navigator.platform) && (
            <button type="button" className="button" disabled={folderDisabled} onClick={() => void browse()}>Browse…</button>
          )}
          {root !== undefined && typed !== root && hasRules ? (
            <ConfirmControl
              label="Use this folder…"
              busyLabel="Setting folder…"
              title="Change folders?"
              consequence={FOLDER_CONSEQUENCE}
              confirmLabel="Change folder"
              busy={busy === "folder"}
              disabled={folderDisabled || typed === ""}
              onConfirm={() => useFolder(typed)}
            />
          ) : (
            <button
              type="button"
              className="button"
              disabled={folderDisabled || typed === "" || unchanged}
              onClick={() => void useFolder(typed)}
            >
              {busy === "folder" ? "Setting folder…" : "Use this folder"}
            </button>
          )}
        </div>
        {folderSaved && (
          <p className="notice">
            Folder set. Now create a contract on the Contracts screen.{" "}
            <button type="button" className="button" onClick={onOpenContracts}>
              Go to Contracts
            </button>
          </p>
        )}
      </section>

      <section className="card" aria-labelledby="contract-heading">
        <h2 id="contract-heading">Contract</h2>
        {setupError !== "" && (
          <>
            <p role="alert" className="notice-error">
              {setupError}
            </p>
            <button type="button" className="button" onClick={() => setFolderRevision((n) => n + 1)}>
              Try again
            </button>
          </>
        )}
        {!setupLoaded ? (
          setupError === "" && <p>Loading…</p>
        ) : contract === undefined ? (
          <p>{NO_CONTRACT}</p>
        ) : (
          <>
            <dl className="decision">
              <dt>Name</dt>
              <dd>{contract.name}</dd>
              <dt>Rules</dt>
              <dd>{plural(contract.rules.length, "rule")}</dd>
              <dt>Status</dt>
              <dd>Active</dd>
            </dl>
            {!allows && <p>{NO_RULES}</p>}
          </>
        )}
      </section>

      <section className="card" aria-labelledby="session-heading">
        <h2 id="session-heading">Session</h2>
        {checkError !== "" && <p role="alert" className="notice-error">{checkError}</p>}
        {liveError !== "" && <p role="alert" className="notice-error">{liveError}</p>}
        {!sessionsLoaded ? (
          <p>Loading…</p>
        ) : current === undefined ? (
          <p>No session yet. Start one below.</p>
        ) : (
          <SessionCard session={current} />
        )}
        {(busy === "start" || current?.state === "starting") && (
          <p className="muted">Waiting for Claude to open in Terminal…</p>
        )}
        <div className="toolbar">
          <button
            type="button"
            className="button button-primary"
            ref={startRef}
            disabled={reason !== undefined || busy !== undefined}
            onClick={() => void start()}
          >
            {busy === "start" ? "Starting…" : "Start session"}
          </button>
          {(current?.state === "active" || current?.state === "starting") && (
            <ConfirmControl
              label="Stop session…"
              busyLabel="Stopping…"
              title="Stop this session?"
              consequence={STOP_CONSEQUENCE}
              confirmLabel="Stop session"
              busy={busy === "stop"}
              disabled={busy !== undefined}
              danger
              onConfirm={() => stop(current)}
            />
          )}
        </div>
        {reason !== undefined && <p className="hint">{reason}</p>}
        <p className="hint">{START_HINT}</p>
      </section>

      <section aria-labelledby="earlier-heading">
        <h2 id="earlier-heading">Earlier sessions</h2>
        {!sessionsLoaded ? (
          <p>Loading…</p>
        ) : earlier.length === 0 ? (
          <p>No earlier sessions.</p>
        ) : (
          <table className="audit-table">
            <thead>
              <tr>
                <th scope="col">State</th>
                <th scope="col">Data</th>
                <th scope="col">Started</th>
                <th scope="col">Stopped</th>
                <th scope="col">Folder</th>
              </tr>
            </thead>
            <tbody>
              {earlier.map((session) => (
                <tr key={session.id}>
                  <td>
                    {stateText(session.state)}
                    {session.state === "failed" && session.error !== undefined && `: ${session.error.message}`}
                  </td>
                  <td>
                    <ProvenanceBadge provenance={session.provenance} />
                  </td>
                  <td>{when(session.startedAt)}</td>
                  <td>{when(session.stoppedAt)}</td>
                  <td>
                    <code>{session.workspaceRoot}</code>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </section>
    </div>
  );
}
