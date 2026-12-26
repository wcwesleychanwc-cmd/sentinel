// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import type {
  Agent,
  AppStatus,
  ApprovalRequest,
  ApprovalStatus,
  OutsideContentLock,
  SecurityContract,
  Transport,
} from "@sentinel/shared-types";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import appStatusFixtures from "../../../tests/fixtures/AppStatus.json";
import { App, SECTIONS } from "./App";
import { expectNoAxeViolations } from "./test/axe";
import { POLL_MS } from "./screens/Approvals";
import { MockTransport } from "./transport/mock";

afterEach(cleanup);

const mockStatus = (appStatusFixtures as AppStatus[])[0];
// Only getAppStatus is needed for the shell; the Contracts test below adds listContracts.
const transportWith = (getAppStatus: () => Promise<AppStatus>, extra: Partial<Transport> = {}): Transport =>
  ({ getAppStatus, ...extra }) as unknown as Transport;
const mockTransport = transportWith(async () => mockStatus);
const realTransport = transportWith(async () => ({ ...mockStatus, provenance: "real" }));
const failingTransport = transportWith(() => Promise.reject({ code: "transport_unavailable", message: "down" }));

describe("App shell", () => {
  it("puts the skip link first and points it at #main", async () => {
    render(<App transport={mockTransport} />);
    await screen.findByText("Mock data", { selector: ".badge" });

    const skip = screen.getByRole("link", { name: "Skip to main content" });
    const firstFocusable = document.querySelector<HTMLElement>(
      'a[href], button, input, select, textarea, [tabindex]:not([tabindex="-1"])',
    );
    expect(firstFocusable).toBe(skip);
    expect(skip.getAttribute("href")).toBe("#main");
    expect(document.getElementById("main")?.tagName).toBe("MAIN");
  });

  it("has header, navigation and main landmarks", async () => {
    render(<App transport={mockTransport} />);
    await screen.findByText("Mock data", { selector: ".badge" });
    expect(screen.getByRole("banner")).toBeTruthy();
    expect(screen.getByRole("navigation", { name: "Sections" })).toBeTruthy();
    expect(screen.getByRole("main")).toBeTruthy();
  });

  it("lists the eight sections in order", async () => {
    render(<App transport={mockTransport} />);
    await screen.findByText("Mock data", { selector: ".badge" });
    const nav = screen.getByRole("navigation", { name: "Sections" });
    expect(within(nav).getAllByRole("button").map((b) => b.textContent)).toEqual([
      "Status",
      "Contracts",
      "Sessions",
      "Live Lens",
      "Safety drill",
      "Approvals",
      "Evidence",
      "Settings",
    ]);
    expect(SECTIONS).toHaveLength(8);
    expect(screen.queryByText("Not built yet.")).toBeNull();
  });

  it("opens Sessions and Live Lens from the nav, with their own headings", async () => {
    render(<App transport={new MockTransport()} />);
    // The header badge only: the full mock also shows the badge on the Status screen.
    await screen.findByText("Mock data", { selector: ".app-header .badge" });

    fireEvent.click(screen.getByRole("button", { name: "Sessions" }));
    expect(screen.getByRole("heading", { level: 1, name: "Sessions" })).toBeTruthy();
    expect(await screen.findByText("Folder Claude works in")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "Live Lens" }));
    expect(screen.getByRole("heading", { level: 1, name: "Live Lens" })).toBeTruthy();
    expect(await screen.findByText(/^Counts for this session across \d+ displayed events/)).toBeTruthy();
  });

  it("guides an empty Mac workspace to Sessions without reporting a polling failure", async () => {
    const listContracts = vi.fn(async () => []);
    const transport = transportWith(async () => ({ ...mockStatus, platform: "macos" as const }), {
      getWorkspace: async () => ({ provenance: "real" }),
      subscribeEvents: async () => () => {},
      listContracts,
      listSessions: async () => [],
      listApprovals: async () => { throw new Error("no workspace"); },
      getOutsideContentLock: async () => { throw new Error("no workspace"); },
    });
    render(<App transport={transport} />);
    fireEvent.click(await screen.findByRole("button", { name: "Choose a project folder" }));
    expect(await screen.findByText("Choose a folder first.")).toBeTruthy();
    expect(screen.queryByText(/Could not check for waiting/)).toBeNull();
    expect(listContracts).not.toHaveBeenCalled();
  });

  it("Sessions sends the user to Contracts after a folder is set", async () => {
    const transport = transportWith(async () => mockStatus, {
      getWorkspace: vi.fn(async () => ({ workspaceRoot: "/ws/demo", provenance: "mock" as const })),
      listSessions: vi.fn(async () => []),
      listContracts: vi.fn(async () => []),
      setWorkspace: vi.fn(async ({ workspaceRoot }: { workspaceRoot: string }) => ({
        workspaceRoot,
        provenance: "mock" as const,
      })),
      subscribeEvents: vi.fn(async () => () => {}),
    } as Partial<Transport>);
    render(<App transport={transport} />);
    await screen.findByText("Mock data", { selector: ".badge" });
    fireEvent.click(screen.getByRole("button", { name: "Sessions" }));
    const input = (await screen.findByLabelText("Folder Claude works in")) as HTMLInputElement;
    await waitFor(() => expect(input.value).toBe("/ws/demo"));
    fireEvent.change(input, { target: { value: "/ws/other" } });
    fireEvent.click(screen.getByRole("button", { name: "Use this folder" }));
    fireEvent.click(await screen.findByRole("button", { name: "Go to Contracts" }));
    expect(screen.getByRole("heading", { level: 1, name: "Contracts" })).toBeTruthy();
  });

  it("switches section on activation, marks it current and moves focus to its heading", async () => {
    render(<App transport={mockTransport} />);
    await screen.findByText("Mock data", { selector: ".badge" });

    const approvals = screen.getByRole("button", { name: "Approvals" });
    fireEvent.click(approvals);

    expect(approvals.getAttribute("aria-current")).toBe("page");
    expect(screen.getByRole("button", { name: "Status" }).getAttribute("aria-current")).toBeNull();
    const heading = screen.getByRole("heading", { level: 1, name: "Approvals" });
    expect(document.activeElement).toBe(heading);
  });

  it("starts a new section at its top, not at the last one's scroll position", async () => {
    render(<App transport={mockTransport} />);
    document.documentElement.scrollTop = 400;
    fireEvent.click(await screen.findByRole("button", { name: "Approvals" }));
    expect(document.documentElement.scrollTop).toBe(0);
  });

  it("shows the mock banner and the demo title for mock provenance", async () => {
    render(<App transport={mockTransport} />);
    await screen.findByText("Mock data", { selector: ".badge" });
    expect(screen.getByText("Demo mode: mock data. This is not real protection.").className).toBe("mock-banner");
    expect(document.title).toBe("SENTINEL (DEMO: mock data)");
  });

  it("shows real data with a neutral badge", async () => {
    render(<App transport={realTransport} />);
    await screen.findByText("Real data", { selector: ".badge" });
    expect(screen.getByText("Real data").className).toBe("badge badge-real");
  });

  it("shows the error code in an alert when the backend is unavailable", async () => {
    render(<App transport={failingTransport} />);
    const alert = await screen.findByRole("alert");
    expect(alert.textContent).toBe("Error: transport_unavailable");
  });

  it("passes an axe check on the shell", async () => {
    const { container } = render(<App transport={mockTransport} />);
    await screen.findByText("Mock data", { selector: ".badge" });
    await expectNoAxeViolations(container);
  });

  it("gives the injected transport to the Contracts section", async () => {
    const listContracts = vi.fn(async () => [] as SecurityContract[]);
    render(<App transport={transportWith(async () => mockStatus, { listContracts })} />);
    await screen.findByText("Mock data", { selector: ".badge" });
    fireEvent.click(screen.getByRole("button", { name: "Contracts" }));
    expect(await screen.findByText("No contracts yet.")).toBeTruthy();
    expect(listContracts).toHaveBeenCalledWith({});
  });

  it("opens the Safety drill section without running the drill", async () => {
    const runSafetyDrill = vi.fn();
    render(<App transport={transportWith(async () => mockStatus, { runSafetyDrill } as Partial<Transport>)} />);
    await screen.findByText("Mock data", { selector: ".badge" });
    fireEvent.click(screen.getByRole("button", { name: "Safety drill" }));
    expect(screen.getByRole("heading", { level: 1, name: "Safety drill" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Run safety drill" })).toBeTruthy();
    expect(runSafetyDrill).not.toHaveBeenCalled();
  });

  it("gives the injected transport to the Approvals section", async () => {
    const listApprovals = vi.fn(async () => []);
    render(<App transport={transportWith(async () => mockStatus, { listApprovals })} />);
    await screen.findByText("Mock data", { selector: ".badge" });
    fireEvent.click(screen.getByRole("button", { name: /^Approvals/ }));
    expect(await screen.findByText("No approval requests.")).toBeTruthy();
    expect(listApprovals).toHaveBeenCalledWith({});
    expect(screen.queryByText("Not built yet.")).toBeNull();
  });
});

// Far-future and long-past expiries, so the count does not depend on the wall clock.
const FUTURE = "2099-12-31T23:59:00Z";
const PAST = "2000-01-01T00:00:00Z";
const approval = (n: number, expiresAt: string, status: ApprovalStatus = "pending"): ApprovalRequest => ({
  id: `apr_01J9Z3K8V0XQ7T5R2M4NAPR${String(n).padStart(3, "0")}`,
  actionId: `act_01J9Z3K8V0XQ7T5R2M4NACT${String(n).padStart(3, "0")}`,
  sessionId: "ses_01J9Z3K8V0XQ7T5R2M4NSES201",
  summary: `Action ${n}`,
  status,
  requestedAt: "2000-01-01T00:00:00Z",
  expiresAt,
  provenance: "mock",
});

describe("App: approvals waiting outside the Approvals screen", () => {
  beforeEach(() => {
    vi.useFakeTimers({ toFake: ["setInterval", "clearInterval"] });
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  const tick = async (): Promise<void> => {
    await act(async () => {
      vi.advanceTimersByTime(POLL_MS);
    });
  };

  it("counts the open requests on the nav and in a banner, and checks again every POLL_MS", async () => {
    const listApprovals = vi.fn(async () => [approval(1, FUTURE), approval(2, FUTURE), approval(3, PAST)]);
    render(<App transport={transportWith(async () => mockStatus, { listApprovals })} />);

    await screen.findByRole("button", { name: "Approvals (2)" });
    expect(screen.getByText("2 actions are waiting for your approval.", { selector: "output" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Review" })).toBeTruthy();
    expect(listApprovals).toHaveBeenCalledWith({ status: "pending" });

    const before = listApprovals.mock.calls.length;
    await tick();
    expect(listApprovals).toHaveBeenCalledTimes(before + 1);
  });

  it("uses the singular for one open request", async () => {
    render(<App transport={transportWith(async () => mockStatus, { listApprovals: vi.fn(async () => [approval(1, FUTURE)]) })} />);
    expect(await screen.findByText("1 action is waiting for your approval.", { selector: "output" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Approvals (1)" })).toBeTruthy();
  });

  it("shows a zero count and no banner when only expired requests are left", async () => {
    render(<App transport={transportWith(async () => mockStatus, { listApprovals: vi.fn(async () => [approval(1, PAST)]) })} />);
    await screen.findByRole("button", { name: "Approvals (0)" });
    expect(screen.queryByRole("button", { name: "Review" })).toBeNull();
  });

  it("shows no count after a failed check, rather than the last one", async () => {
    const listApprovals = vi
      .fn<Transport["listApprovals"]>()
      .mockResolvedValueOnce([approval(1, FUTURE)])
      .mockRejectedValueOnce({ code: "transport_unavailable", message: "down" });
    render(<App transport={transportWith(async () => mockStatus, { listApprovals })} />);
    await screen.findByRole("button", { name: "Approvals (1)" });

    await tick();

    expect(screen.getByRole("button", { name: "Approvals" })).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Review" })).toBeNull();
  });

  it("Review opens Approvals, where the count is hidden and the app stops asking for pending requests", async () => {
    const listApprovals = vi.fn(async () => [approval(1, FUTURE)]);
    render(<App transport={transportWith(async () => mockStatus, { listApprovals })} />);

    fireEvent.click(await screen.findByRole("button", { name: "Review" }));

    expect(screen.getByRole("heading", { level: 1, name: "Approvals" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Approvals" }).getAttribute("aria-current")).toBe("page");
    expect(screen.queryByRole("button", { name: "Review" })).toBeNull();
    listApprovals.mockClear();
    await tick();
    expect(listApprovals).not.toHaveBeenCalledWith({ status: "pending" });
  });

  it("passes an axe check with the banner shown", async () => {
    const { container } = render(
      <App transport={transportWith(async () => mockStatus, { listApprovals: vi.fn(async () => [approval(1, FUTURE)]) })} />,
    );
    await screen.findByRole("button", { name: "Review" });
    await expectNoAxeViolations(container);
  });
});

describe("App: sections keep their work", () => {
  const agent: Agent = {
    id: "agt_test",
    kind: "claude_code",
    displayName: "Demo agent",
    status: "configured",
    provenance: "simulated",
    createdAt: "2026-12-01T09:00:00Z",
    updatedAt: "2026-12-01T09:00:00Z",
  };
  const template: SecurityContract = {
    id: "ctr_draft",
    agentId: "agt_test",
    name: "Drafted contract",
    status: "proposed",
    defaultEffect: "deny",
    proposalSource: "template",
    intent: "Read the project",
    rules: [],
    provenance: "simulated",
    createdAt: "2026-12-20T09:00:00Z",
    updatedAt: "2026-12-20T09:00:00Z",
  };
  const contractsTransport = (extra: Partial<Transport> = {}) =>
    transportWith(async () => mockStatus, {
      getWorkspace: vi.fn(async () => ({ workspaceRoot: "/ws/demo", provenance: "mock" as const })),
      listContracts: vi.fn(async () => []),
      listAgents: vi.fn(async () => [agent]),
      listAiAccounts: vi.fn(async () => []),
      getCloudModelStatus: vi.fn(async () => []),
      getLocalModelStatus: vi.fn(async () => mockStatus.localModel),
      ...extra,
    });

  it("keeps Contracts mounted but hidden, so an unsaved editor keeps its text and nav does not reset it", async () => {
    render(<App transport={contractsTransport()} />);
    await screen.findByText("Mock data", { selector: ".badge" });
    fireEvent.click(screen.getByRole("button", { name: "Contracts" }));
    fireEvent.click(await screen.findByRole("button", { name: "New contract" }));
    await screen.findByRole("option", { name: "Demo agent" });
    fireEvent.change(screen.getByLabelText("Name"), { target: { value: "Unsaved name" } });

    fireEvent.click(screen.getByRole("button", { name: "Status" }));
    expect(screen.queryByRole("textbox", { name: "Name" })).toBeNull();
    expect(screen.getByLabelText("Name").closest("[hidden]")).not.toBeNull();

    fireEvent.click(screen.getByRole("button", { name: "Contracts" }));
    expect((screen.getByRole("textbox", { name: "Name" }) as HTMLInputElement).value).toBe("Unsaved name");
    // Choosing the section that is already shown leaves the editor open.
    fireEvent.click(screen.getByRole("button", { name: "Contracts" }));
    expect(screen.getByRole("heading", { level: 2, name: "New contract" })).toBeTruthy();
  });

  it("a draft that finishes while another section is shown keeps its result and does not take focus", async () => {
    let finish!: (contract: SecurityContract) => void;
    const generateProposedContract = vi.fn(
      () =>
        new Promise<SecurityContract>((resolve) => {
          finish = resolve;
        }),
    );
    render(<App transport={contractsTransport({ generateProposedContract })} />);
    await screen.findByText("Mock data", { selector: ".badge" });
    fireEvent.click(screen.getByRole("button", { name: "Contracts" }));
    fireEvent.click(await screen.findByRole("button", { name: "Draft with AI" }));
    await screen.findByRole("option", { name: "Demo agent" });
    fireEvent.change(screen.getByLabelText("Describe the task"), { target: { value: "Read the project" } });
    fireEvent.click(screen.getByRole("radio", { name: "Built-in template (no AI)" }));
    fireEvent.click(screen.getByRole("button", { name: "Draft contract" }));

    fireEvent.click(screen.getByRole("button", { name: "Status" }));
    const statusHeading = screen.getByRole("heading", { level: 1, name: "Status" });
    await act(async () => finish(template));

    expect(generateProposedContract).toHaveBeenCalledTimes(1);
    expect(document.activeElement).toBe(statusHeading);
    fireEvent.click(screen.getByRole("button", { name: "Contracts" }));
    expect(screen.getByRole("heading", { level: 3, name: "Template suggestion: Drafted contract" })).toBeTruthy();
  });

  it("shows Status from the backend first, with no 'Not built yet.' placeholder", async () => {
    render(<App transport={transportWith(async () => mockStatus)} />);
    await screen.findByText("Mock data", { selector: ".badge" });
    expect(screen.getByRole("heading", { level: 1, name: "Status" })).toBeTruthy();
    expect(screen.getByText("SENTINEL asks you before risky actions. Nothing here is verified protection yet.")).toBeTruthy();
    expect(screen.queryByText("Not built yet.")).toBeNull();
  });

  it("opens Settings with the local model form", async () => {
    render(<App transport={contractsTransport()} />);
    await screen.findByText("Mock data", { selector: ".badge" });
    fireEvent.click(screen.getByRole("button", { name: "Settings" }));
    expect(await screen.findByRole("checkbox", { name: "Use a local AI model" })).toBeTruthy();
  });
});

describe("App: outside-content lock banner", () => {
  beforeEach(() => {
    vi.useFakeTimers({ toFake: ["setInterval", "clearInterval"] });
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  const tick = async (): Promise<void> => {
    await act(async () => {
      vi.advanceTimersByTime(POLL_MS);
    });
  };
  const locked = (source?: string): OutsideContentLock => ({
    locked: true,
    lockedAt: "2026-12-20T10:08:00Z",
    ...(source === undefined ? {} : { source }),
    provenance: "mock",
  });
  const unlocked: OutsideContentLock = { locked: false, provenance: "mock" };
  const CHECK_FAILED = "Could not check for waiting approvals or outside content. Trying again every few seconds.";
  const BANNER = "Claude read outside content (api.example.com:443). Running commands and contacting new sites now needs your OK.";
  // A transport whose lock answers are set per test. Approvals is empty unless a test overrides it.
  const lockTransport = (getOutsideContentLock: () => Promise<OutsideContentLock>, extra: Partial<Transport> = {}) =>
    transportWith(async () => mockStatus, {
      listApprovals: vi.fn(async () => []),
      getOutsideContentLock: vi.fn(getOutsideContentLock),
      ...extra,
    });

  it("shows the source above the heading, and keeps it on every section", async () => {
    const getOutsideContentLock = vi.fn(async () => locked("api.example.com:443"));
    render(<App transport={transportWith(async () => mockStatus, { listApprovals: vi.fn(async () => []), getOutsideContentLock })} />);
    const banner = await screen.findByText(BANNER);
    const heading = screen.getByRole("heading", { level: 1, name: "Status" });
    expect(banner.closest(".lock-banner")).not.toBeNull();
    expect(within(banner.closest(".lock-banner") as HTMLElement).getByText("Mock data", { selector: ".badge" })).toBeTruthy();
    expect(banner.compareDocumentPosition(heading) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: /^Approvals/ }));
    expect(screen.getByText(BANNER)).toBeTruthy();
    const before = getOutsideContentLock.mock.calls.length;
    await tick();
    expect(getOutsideContentLock.mock.calls.length).toBeGreaterThan(before);
  });

  it("announces the lock in a live region that was there before it turned on", async () => {
    const getOutsideContentLock = vi.fn(async () => unlocked);
    render(<App transport={lockTransport(getOutsideContentLock)} />);
    await waitFor(() => expect(getOutsideContentLock).toHaveBeenCalled());
    const regions = screen.getAllByRole("status");
    getOutsideContentLock.mockResolvedValue(locked());
    await tick();
    const region = (await screen.findByText(/^Claude read outside content/)).closest("output") as HTMLElement;
    expect(regions).toContain(region);
  });

  it("omits the parentheses when the lock gives no source", async () => {
    render(<App transport={lockTransport(async () => locked())} />);
    expect(
      await screen.findByText("Claude read outside content. Running commands and contacting new sites now needs your OK."),
    ).toBeTruthy();
  });

  it("shows no banner and no alert when no check has ever succeeded, but says the check failed", async () => {
    const getOutsideContentLock = vi.fn(() => Promise.reject({ code: "internal", message: "down" }));
    render(<App transport={transportWith(async () => mockStatus, { listApprovals: vi.fn(async () => []), getOutsideContentLock })} />);
    await waitFor(() => expect(getOutsideContentLock).toHaveBeenCalledTimes(1));
    await tick();
    expect(getOutsideContentLock).toHaveBeenCalledTimes(2);
    expect(screen.queryByText(BANNER)).toBeNull();
    expect(screen.queryByRole("alert")).toBeNull();
    expect(screen.getByText(CHECK_FAILED)).toBeTruthy();
  });

  it("keeps the banner when a later check fails, because an error never hides a lock", async () => {
    const getOutsideContentLock = vi
      .fn<() => Promise<OutsideContentLock>>()
      .mockResolvedValueOnce(locked("api.example.com:443"))
      .mockRejectedValue({ code: "internal", message: "down" });
    render(<App transport={transportWith(async () => mockStatus, { listApprovals: vi.fn(async () => []), getOutsideContentLock })} />);
    await screen.findByText(BANNER);

    await tick();
    await tick();

    expect(screen.getByText(BANNER)).toBeTruthy();
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("a failed approvals check is said on other sections until one works, and not on Approvals, which shows its own error", async () => {
    const listApprovals = vi.fn(() => Promise.reject({ code: "internal", message: "down" }) as Promise<ApprovalRequest[]>);
    render(<App transport={lockTransport(async () => unlocked, { listApprovals })} />);
    expect((await screen.findByText(CHECK_FAILED)).tagName).toBe("OUTPUT");

    fireEvent.click(screen.getByRole("button", { name: "Approvals" }));
    expect(screen.queryByText(CHECK_FAILED)).toBeNull();

    listApprovals.mockImplementation(async () => []);
    fireEvent.click(screen.getByRole("button", { name: "Status" }));
    await screen.findByRole("button", { name: "Approvals (0)" });
    expect(screen.queryByText(CHECK_FAILED)).toBeNull();
  });

  it("puts the banner text in a live region that is already there, so a screen reader announces it", async () => {
    const getOutsideContentLock = vi
      .fn<() => Promise<OutsideContentLock>>()
      .mockResolvedValueOnce(unlocked)
      .mockResolvedValue(locked("api.example.com:443"));
    render(<App transport={lockTransport(getOutsideContentLock)} />);
    await screen.findByText("Mock data", { selector: ".badge" });
    const regions = [...document.querySelectorAll("main output")];

    await tick();

    expect(regions).toContain(await screen.findByText(BANNER));
  });

  it("a failing approvals check does not hide the lock banner", async () => {
    const listApprovals = vi.fn(() => Promise.reject({ code: "internal", message: "down" }));
    render(<App transport={lockTransport(async () => locked("api.example.com:443"), { listApprovals })} />);
    await screen.findByText(BANNER);
    await tick();
    expect(screen.getByText(BANNER)).toBeTruthy();
  });

  it("a failing lock check does not hide the approvals count", async () => {
    const listApprovals = vi.fn(async () => [approval(1, FUTURE)]);
    render(
      <App transport={lockTransport(() => Promise.reject({ code: "internal", message: "down" }), { listApprovals })} />,
    );
    expect(await screen.findByRole("button", { name: "Approvals (1)" })).toBeTruthy();
  });

  it("Clear asks first, then clears with userConfirmed and removes the banner", async () => {
    const clearOutsideContentLock = vi.fn(async () => unlocked);
    render(
      <App
        transport={lockTransport(async () => locked("api.example.com:443"), {
          clearOutsideContentLock,
        })}
      />,
    );
    await screen.findByText(BANNER);

    fireEvent.click(screen.getByRole("button", { name: "Clear…" }));
    const dialog = await screen.findByRole("alertdialog");
    expect(within(dialog).getByText("Clear the outside-content lock?")).toBeTruthy();
    await waitFor(() => expect(document.activeElement).toBe(within(dialog).getByRole("button", { name: "Cancel" })));
    expect(dialog.getAttribute("aria-describedby")).toBeTruthy();
    expect(
      within(dialog).getByText(
        "Web pages can hide instructions meant to trick Claude. Clear this only if you trust what it read, or after you started a new Claude session.",
      ),
    ).toBeTruthy();
    expect(clearOutsideContentLock).not.toHaveBeenCalled();
    fireEvent.click(within(dialog).getByRole("button", { name: "Clear" }));

    await waitFor(() => expect(screen.queryByText(BANNER)).toBeNull());
    expect(clearOutsideContentLock).toHaveBeenCalledWith({ userConfirmed: true });
    await waitFor(() => expect(document.activeElement).toBe(screen.getByRole("heading", { level: 1 })));
  });

  it("shows the lock state the clear returns, so a lock that is still on keeps the banner", async () => {
    render(
      <App
        transport={lockTransport(async () => locked("api.example.com:443"), {
          clearOutsideContentLock: vi.fn(async () => locked("api.example.com:443")),
        })}
      />,
    );
    await screen.findByText(BANNER);
    fireEvent.click(screen.getByRole("button", { name: "Clear…" }));
    fireEvent.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Clear" }));

    await waitFor(() => expect(screen.getByRole("button", { name: "Clear…" })).toBeTruthy());
    expect(screen.getByText(BANNER)).toBeTruthy();
  });

  it("a failed clear shows the error in an alert and keeps the banner", async () => {
    render(
      <App
        transport={lockTransport(async () => locked("api.example.com:443"), {
          clearOutsideContentLock: vi.fn(() => Promise.reject({ code: "internal", message: "audit write failed" })),
        })}
      />,
    );
    await screen.findByText(BANNER);
    fireEvent.click(screen.getByRole("button", { name: "Clear…" }));
    fireEvent.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Clear" }));

    expect((await screen.findByRole("alert")).textContent).toBe("Error: internal: audit write failed");
    expect(screen.getByText(BANNER)).toBeTruthy();
  });

  it("a check that started before a clear does not bring the old banner back", async () => {
    let finishCheck!: (value: OutsideContentLock) => void;
    const getOutsideContentLock = vi
      .fn<() => Promise<OutsideContentLock>>()
      .mockResolvedValueOnce(locked("api.example.com:443"))
      .mockImplementationOnce(() => new Promise<OutsideContentLock>((resolve) => (finishCheck = resolve)))
      .mockResolvedValue(unlocked);
    render(
      <App
        transport={transportWith(async () => mockStatus, {
          listApprovals: vi.fn(async () => []),
          getOutsideContentLock,
          clearOutsideContentLock: vi.fn(async () => unlocked),
        })}
      />,
    );
    await screen.findByText(BANNER);
    await tick();
    expect(getOutsideContentLock).toHaveBeenCalledTimes(2);

    fireEvent.click(screen.getByRole("button", { name: "Clear…" }));
    fireEvent.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Clear" }));
    await waitFor(() => expect(screen.queryByText(BANNER)).toBeNull());

    await act(async () => finishCheck(locked("api.example.com:443")));
    expect(screen.queryByText(BANNER)).toBeNull();
  });

  it("passes an axe check with the banner shown", async () => {
    const { container } = render(<App transport={lockTransport(async () => locked("api.example.com:443"))} />);
    await screen.findByText(BANNER);
    await expectNoAxeViolations(container);
  });
});
