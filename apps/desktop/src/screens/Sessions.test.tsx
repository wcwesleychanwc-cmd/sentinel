// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import type { EventEnvelope, ProtectedSession, SecurityContract, Transport, WorkspaceStatus } from "@sentinel/shared-types";
import { afterEach, describe, expect, it, vi } from "vitest";
import { expectNoAxeViolations } from "../test/axe";
import { MockTransport } from "../transport/mock";
import { POLL_MS } from "./Approvals";
import { Sessions } from "./Sessions";

afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

// Synthetic ids with the spec's shape.
const AGENT = "agt_01J9Z3K8V0XQ7T5R2M4NAGT301";
const CONTRACT = "ctr_01J9Z3K8V0XQ7T5R2M4NCTR301";
const SESSION = "ses_01J9Z3K8V0XQ7T5R2M4NSES301";

const session = (overrides: Partial<ProtectedSession> = {}): ProtectedSession => ({
  id: SESSION,
  agentId: AGENT,
  contractId: CONTRACT,
  state: "active",
  enforcementLevel: "advisory",
  platform: "macos",
  workspaceRoot: "/ws/demo",
  startedAt: "2026-12-20T10:00:00Z",
  provenance: "mock",
  ...overrides,
});

const contract = (rules: number): SecurityContract => ({
  id: CONTRACT,
  agentId: AGENT,
  name: "Demo contract",
  status: "active",
  defaultEffect: "deny",
  rules: Array.from({ length: rules }, (_, i) => ({
    id: `rul_01J9Z3K8V0XQ7T5R2M4NRUL${i}`,
    contractId: CONTRACT,
    effect: "allow" as const,
    actionKind: "file_read" as const,
    resource: `/ws/demo/${i}`,
    enabled: true,
  })),
  provenance: "mock",
  createdAt: "2026-12-20T09:00:00Z",
  updatedAt: "2026-12-20T09:00:00Z",
});

const stub = (overrides: Partial<Transport>): Transport =>
  Object.assign(new MockTransport(), overrides) as unknown as Transport;

/** A transport with a folder, an active contract and the given sessions. Live events can be sent with `emit`. */
function sessionsTransport(
  sessions: ProtectedSession[],
  rules = 7,
  extra: Partial<Transport> = {},
): { transport: Transport; emit: (event: EventEnvelope) => void } {
  let onEvent: (event: EventEnvelope) => void = () => {};
  const transport = stub({
    getWorkspace: vi.fn(async (): Promise<WorkspaceStatus> => ({ workspaceRoot: "/ws/demo", provenance: "mock" })),
    listContracts: vi.fn(async () => [contract(rules)]),
    listSessions: vi.fn(async () => sessions),
    subscribeEvents: vi.fn(async (_req, handler) => {
      onEvent = handler;
      return () => {};
    }),
    ...extra,
  });
  return { transport, emit: (event) => onEvent(event) };
}

const renderSessions = (transport: Transport, onOpenContracts = vi.fn()) =>
  render(<Sessions transport={transport} onOpenContracts={onOpenContracts} />);

/** Resolves once the folder and contract have loaded and Start can be pressed. */
const startButton = async (): Promise<HTMLButtonElement> => {
  const button = screen.getByRole("button", { name: "Start session" }) as HTMLButtonElement;
  await waitFor(() => expect(button.disabled).toBe(false));
  return button;
};

describe("Sessions: folder", () => {
  it("shows the current folder, the plain hint, and passes an axe check", async () => {
    const { transport } = sessionsTransport([]);
    const { container } = renderSessions(transport);
    const input = (await screen.findByLabelText("Folder Claude works in")) as HTMLInputElement;
    expect(input.getAttribute("autocapitalize")).toBe("none");
    await waitFor(() => expect(input.value).toBe("/ws/demo"));
    expect(
      screen.getByText(
        "Paste the full path of a folder, such as /Users/you/my-project. Claude works in this folder, within what your contract allows.",
      ),
    ).toBeTruthy();
    await waitFor(() => expect(screen.getByRole("button", { name: "Use this folder" })).toBeTruthy());
    await expectNoAxeViolations(container);
  });

  it("asks through a confirmation before a folder change that would reset a contract with rules", async () => {
    const setWorkspace = vi.fn(async ({ workspaceRoot }: { workspaceRoot: string }) => ({
      workspaceRoot,
      provenance: "mock" as const,
    }));
    const onOpenContracts = vi.fn();
    const { transport } = sessionsTransport([], 7, { setWorkspace });
    renderSessions(transport, onOpenContracts);
    const input = (await screen.findByLabelText("Folder Claude works in")) as HTMLInputElement;
    await waitFor(() => expect(input.value).toBe("/ws/demo"));

    fireEvent.change(input, { target: { value: "/ws/other" } });
    fireEvent.click(await screen.findByRole("button", { name: "Use this folder…" }));
    const dialog = await screen.findByRole("alertdialog");
    expect(within(dialog).getByText("Change folders?")).toBeTruthy();
    expect(
      within(dialog).getByText(
        "Your current contract is for the old folder. Changing folders starts over with a contract that allows nothing.",
      ),
    ).toBeTruthy();
    expect(setWorkspace).not.toHaveBeenCalled();

    fireEvent.click(within(dialog).getByRole("button", { name: "Change folder" }));
    await waitFor(() => expect(setWorkspace).toHaveBeenCalledWith({ workspaceRoot: "/ws/other" }));
    expect(await screen.findByText("Folder set. Now create a contract on the Contracts screen.")).toBeTruthy();
    fireEvent.click(await screen.findByRole("button", { name: "Go to Contracts" }));
    expect(onOpenContracts).toHaveBeenCalledTimes(1);
  });

  it("changes the folder without a confirmation when the contract has no rules", async () => {
    const setWorkspace = vi.fn(async ({ workspaceRoot }: { workspaceRoot: string }) => ({
      workspaceRoot,
      provenance: "mock" as const,
    }));
    const { transport } = sessionsTransport([], 0, { setWorkspace });
    renderSessions(transport);
    const input = (await screen.findByLabelText("Folder Claude works in")) as HTMLInputElement;
    await waitFor(() => expect(input.value).toBe("/ws/demo"));
    fireEvent.change(input, { target: { value: "/ws/other" } });
    fireEvent.click(screen.getByRole("button", { name: "Use this folder" }));
    await waitFor(() => expect(setWorkspace).toHaveBeenCalledWith({ workspaceRoot: "/ws/other" }));
    expect(screen.queryByRole("alertdialog")).toBeNull();
  });

  it("does not offer the folder you already use, and blocks folder changes while a session runs", async () => {
    const { transport } = sessionsTransport([session({ state: "active" })]);
    renderSessions(transport);
    const input = (await screen.findByLabelText("Folder Claude works in")) as HTMLInputElement;
    await waitFor(() => expect(input.value).toBe("/ws/demo"));
    expect(input.disabled).toBe(true);
    expect(screen.getByText("Stop the session before you change folders.")).toBeTruthy();
    expect((screen.getByRole("button", { name: "Use this folder" }) as HTMLButtonElement).disabled).toBe(true);
  });
});

describe("Sessions: contract and start", () => {
  it("says a contract with no rules allows nothing, and disables Start with that reason", async () => {
    const { transport } = sessionsTransport([], 0);
    renderSessions(transport);
    expect(await screen.findByText("Demo contract")).toBeTruthy();
    const reason =
      "This contract allows nothing yet, so Claude can't do anything. Create one on the Contracts screen first.";
    expect(screen.getAllByText(reason)).toHaveLength(2);
    await waitFor(() => expect(screen.getByRole("button", { name: "Start session" })).toBeTruthy());
    expect((screen.getByRole("button", { name: "Start session" }) as HTMLButtonElement).disabled).toBe(true);
  });

  it.each([
    ["turned off", { enabled: false }],
    ["a deny rule", { effect: "deny" as const }],
  ])("keeps Start off when every rule is %s, and still asks before a folder change", async (_name, change) => {
    const only = contract(2);
    const { transport } = sessionsTransport([], 2, {
      listContracts: vi.fn(async () => [{ ...only, rules: only.rules.map((rule) => ({ ...rule, ...change })) }]),
    });
    renderSessions(transport);
    expect(await screen.findAllByText(/This contract allows nothing yet/)).toHaveLength(2);
    expect((screen.getByRole("button", { name: "Start session" }) as HTMLButtonElement).disabled).toBe(true);
    fireEvent.change(screen.getByLabelText("Folder Claude works in"), { target: { value: "/ws/other" } });
    expect(screen.getByRole("button", { name: "Use this folder…" })).toBeTruthy();
  });

  it("says there is no active contract when the list has none", async () => {
    const { transport } = sessionsTransport([], 7, { listContracts: vi.fn(async () => []) });
    renderSessions(transport);
    // Shown in the contract section and as the reason Start is off.
    expect(
      await screen.findAllByText("You have no active contract. Create one on the Contracts screen first."),
    ).toHaveLength(2);
    expect((screen.getByRole("button", { name: "Start session" }) as HTMLButtonElement).disabled).toBe(true);
  });

  it("says why the contract can't be read, and reads it again on request", async () => {
    const listContracts = vi
      .fn()
      .mockRejectedValueOnce({ code: "transport_unavailable", message: "no agent" })
      .mockResolvedValue([]);
    const { transport } = sessionsTransport([], 7, { listContracts });
    renderSessions(transport);
    expect((await screen.findByRole("alert")).textContent).toBe("Error: transport_unavailable: no agent");
    expect(screen.getByText("Start is off until the folder and contract can be read.")).toBeTruthy();
    expect(screen.queryByText("Loading…")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Try again" }));
    await waitFor(() => expect(screen.queryByRole("alert")).toBeNull());
  });

  it("starts with the contract and folder, waits for Claude, then shows Running from the event", async () => {
    const startSession = vi.fn(async () => session({ state: "starting" }));
    const { transport, emit } = sessionsTransport([], 7, { startSession });
    renderSessions(transport);
    fireEvent.click(await startButton());

    await waitFor(() =>
      expect(startSession).toHaveBeenCalledWith({ agentId: AGENT, contractId: CONTRACT, workspaceRoot: "/ws/demo" }),
    );
    expect(await screen.findByText("Waiting for Claude to open in Terminal…")).toBeTruthy();
    expect(screen.getByText("Opens Claude in a Terminal window, inside limits built from your contract.")).toBeTruthy();

    act(() => emit({ type: "session_changed", payload: session({ state: "active" }) }));
    expect(await screen.findByText("Running", { selector: ".status" })).toBeTruthy();
    expect(screen.queryByText("Waiting for Claude to open in Terminal…")).toBeNull();
  });

  it("shows a conflict from the backend as an error line", async () => {
    const startSession = vi.fn(() =>
      Promise.reject({ code: "conflict", message: "A session is already running." }),
    );
    const { transport } = sessionsTransport([], 7, { startSession });
    renderSessions(transport);
    fireEvent.click(await startButton());
    expect((await screen.findByRole("alert")).textContent).toBe("Error: conflict: A session is already running.");
  });

  it("explains that a session in an unknown state blocks a new start", async () => {
    const { transport } = sessionsTransport([session({ state: "paused" as ProtectedSession["state"] })]);
    renderSessions(transport);
    expect(await screen.findByText("Unknown state", { selector: ".status" })).toBeTruthy();
    expect(screen.getByText("The current session has an unknown state, so a new one can't start.")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Stop session…" })).toBeNull();
  });
});

describe("Sessions: stop and state", () => {
  it("stops a running session through a confirmation, and shows Stopped from the event", async () => {
    const stopSession = vi.fn(async () => session({ state: "stopping" }));
    const { transport, emit } = sessionsTransport([session({ state: "active" })], 7, { stopSession });
    renderSessions(transport);
    fireEvent.click(await screen.findByRole("button", { name: "Stop session…" }));
    const dialog = await screen.findByRole("alertdialog");
    expect(within(dialog).getByText("Claude and any programs it started are closed. Work already saved stays.")).toBeTruthy();
    expect(stopSession).not.toHaveBeenCalled();

    fireEvent.click(within(dialog).getByRole("button", { name: "Stop session" }));
    await waitFor(() => expect(stopSession).toHaveBeenCalledWith({ sessionId: SESSION }));
    expect(await screen.findByText("Stopping…", { selector: ".status" })).toBeTruthy();

    act(() => emit({ type: "session_changed", payload: session({ state: "stopped", stoppedAt: "2026-12-20T10:30:00Z" }) }));
    expect(await screen.findByText("Stopped", { selector: ".status" })).toBeTruthy();
    await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
    expect(screen.queryByRole("button", { name: "Stop session…" })).toBeNull();
  });

  it("stops a session that is still starting", async () => {
    const error = { code: "session_state_invalid" as const, message: "The session was stopped before Claude started." };
    const stopSession = vi.fn(async () => session({ state: "failed", error }));
    const { transport } = sessionsTransport([session({ state: "starting" })], 7, { stopSession });
    renderSessions(transport);
    fireEvent.click(await screen.findByRole("button", { name: "Stop session…" }));
    fireEvent.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Stop session" }));
    expect(await screen.findByText(error.message, { selector: ".notice-error" })).toBeTruthy();
    expect(stopSession).toHaveBeenCalledWith({ sessionId: SESSION });
    expect(screen.queryByRole("button", { name: "Stop session…" })).toBeNull();
  });

  it("shows Failed with the error message, and Start is allowed again", async () => {
    const failed = session({
      state: "failed",
      error: { code: "enforcement_unavailable", message: "Process isolation is not available." },
    });
    const { transport } = sessionsTransport([failed]);
    renderSessions(transport);
    expect(await screen.findByText("Failed", { selector: ".status" })).toBeTruthy();
    expect(screen.getByText("Process isolation is not available.", { selector: ".notice-error" })).toBeTruthy();
    await startButton();
  });

  it.each([
    ["enforced", "Enforced by your operating system"],
    ["advisory", "Not verified on this computer"],
    ["unsupported", "Not supported on this computer"],
    ["magic", "Not supported on this computer"],
  ])("describes an %s session in plain words", async (level, wording) => {
    const { transport } = sessionsTransport([
      session({ enforcementLevel: level as ProtectedSession["enforcementLevel"] }),
    ]);
    renderSessions(transport);
    expect(await screen.findByText(wording)).toBeTruthy();
  });

  it("says a simulated session was started outside SENTINEL, whatever its level", async () => {
    const { transport } = sessionsTransport([session({ provenance: "simulated", enforcementLevel: "enforced" })]);
    renderSessions(transport);
    expect(
      await screen.findByText("Simulated: Claude was started outside SENTINEL, so only the hook checks it."),
    ).toBeTruthy();
    expect(screen.queryByText("Enforced by your operating system")).toBeNull();
  });

  it("lists earlier sessions newest first, ten at most, without the current one", async () => {
    const list = Array.from({ length: 12 }, (_, i) =>
      session({ id: `ses_01J9Z3K8V0XQ7T5R2M4NSES${String(i).padStart(3, "0")}`, state: i === 0 ? "active" : "stopped", workspaceRoot: `/ws/s${i}` }),
    );
    const { transport } = sessionsTransport(list);
    renderSessions(transport);
    const table = await screen.findByRole("table");
    const rows = within(table).getAllByRole("row").slice(1);
    expect(rows).toHaveLength(10);
    expect(rows[0].textContent).toContain("/ws/s1");
    expect(rows.some((row) => row.textContent?.includes("/ws/s0"))).toBe(false);
  });
});

describe("Sessions: live updates and checks", () => {
  it("keeps a list that was asked for before a newer event from overwriting it", async () => {
    let answer!: (sessions: ProtectedSession[]) => void;
    const { transport, emit } = sessionsTransport([], 7, {
      listSessions: vi.fn(() => new Promise<ProtectedSession[]>((resolve) => (answer = resolve))),
    });
    renderSessions(transport);
    await waitFor(() => expect(answer).toBeDefined());

    act(() => emit({ type: "session_changed", payload: session({ state: "active" }) }));
    expect(await screen.findByText("Running", { selector: ".status" })).toBeTruthy();

    await act(async () => answer([session({ state: "created" })]));
    expect(screen.getByText("Running", { selector: ".status" })).toBeTruthy();
    expect(screen.queryByText("Not started")).toBeNull();
  });

  it("re-reads the list every POLL_MS, and shows an error line that marks the last state as possibly old", async () => {
    vi.useFakeTimers({ toFake: ["setInterval", "clearInterval"] });
    const listSessions = vi
      .fn<Transport["listSessions"]>()
      .mockResolvedValueOnce([session({ state: "active" })])
      .mockRejectedValueOnce({ code: "internal", message: "down" });
    const { transport } = sessionsTransport([], 7, { listSessions });
    renderSessions(transport);
    expect(await screen.findByText("Running", { selector: ".status" })).toBeTruthy();

    await act(async () => {
      vi.advanceTimersByTime(POLL_MS);
    });

    expect(listSessions).toHaveBeenCalledTimes(2);
    expect(screen.getByText("Running", { selector: ".status" })).toBeTruthy();
    expect((await screen.findByRole("alert")).textContent).toBe(
      "Error: internal: down The session shown may be old.",
    );
  });

  it("shows the live-off line when the event stream fails", async () => {
    const { transport } = sessionsTransport([session({ state: "active" })], 7, {
      subscribeEvents: vi.fn(() => Promise.reject({ code: "transport_unavailable", message: "no stream" })),
    });
    renderSessions(transport);
    expect(
      await screen.findByText("Error: transport_unavailable: no stream Live updates are off. Checking every few seconds."),
    ).toBeTruthy();
  });

  it("stops the poll on unmount", async () => {
    vi.useFakeTimers({ toFake: ["setInterval", "clearInterval"] });
    const listSessions = vi.fn(async () => [session({ state: "active" })]);
    const { transport } = sessionsTransport([], 7, { listSessions });
    const { unmount } = renderSessions(transport);
    await waitFor(() => expect(listSessions).toHaveBeenCalledTimes(1));
    unmount();
    await act(async () => {
      vi.advanceTimersByTime(POLL_MS * 3);
    });
    expect(listSessions).toHaveBeenCalledTimes(1);
  });

  it("unsubscribes when the subscription resolves after unmount", async () => {
    let resolveSubscribe!: (off: () => void) => void;
    const off = vi.fn();
    const { transport } = sessionsTransport([], 7, {
      subscribeEvents: vi.fn(() => new Promise<() => void>((resolve) => (resolveSubscribe = resolve))),
    });
    const { unmount } = renderSessions(transport);
    await waitFor(() => expect(resolveSubscribe).toBeDefined());
    unmount();
    await act(async () => resolveSubscribe(off));
    expect(off).toHaveBeenCalledTimes(1);
  });

  it("shows the demo session as mock, with the mock folder and contract", async () => {
    const { container } = render(<Sessions transport={new MockTransport()} onOpenContracts={vi.fn()} />);
    expect(await screen.findByText("Running", { selector: ".status" })).toBeTruthy();
    expect(screen.getAllByText("Mock data", { selector: ".badge" }).length).toBeGreaterThan(0);
    expect(screen.getByText("Demo workspace contract")).toBeTruthy();
    expect((screen.getByRole("button", { name: "Start session" }) as HTMLButtonElement).disabled).toBe(true);
    await expectNoAxeViolations(container);
  });
});
