// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import type {
  Agent,
  AppStatus,
  ApprovalRequest,
  ApprovalStatus,
  SecurityContract,
  Transport,
} from "@sentinel/shared-types";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import appStatusFixtures from "../../../tests/fixtures/AppStatus.json";
import { App, SECTIONS } from "./App";
import { expectNoAxeViolations } from "./test/axe";
import { POLL_MS } from "./screens/Approvals";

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

  it("lists the five built sections in order, without Live Lens or Sessions", async () => {
    render(<App transport={mockTransport} />);
    await screen.findByText("Mock data", { selector: ".badge" });
    const nav = screen.getByRole("navigation", { name: "Sections" });
    expect(within(nav).getAllByRole("button").map((b) => b.textContent)).toEqual([
      "Status",
      "Contracts",
      "Approvals",
      "Evidence",
      "Settings",
    ]);
    expect(SECTIONS).toHaveLength(5);
    expect(screen.queryByText("Not built yet.")).toBeNull();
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
      listContracts: vi.fn(async () => []),
      listAgents: vi.fn(async () => [agent]),
      listAiAccounts: vi.fn(async () => []),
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
