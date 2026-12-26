// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import type {
  Agent,
  AiAccountStatus,
  CreateContractRequest,
  ErrorEnvelope,
  ListContractsRequest,
  LocalModelStatus,
  PermissionGraph,
  PolicyRule,
  RevokePermissionsResponse,
  RuleUsage,
  SecurityContract,
  Transport,
} from "@sentinel/shared-types";
import { afterEach, describe, expect, it, vi } from "vitest";
import { expectNoAxeViolations } from "../test/axe";
import { MockTransport } from "../transport/mock";
import { Contracts } from "./Contracts";

afterEach(cleanup);

// Synthetic fixtures only. The backend returns newest updatedAt first, so the list is in that order.
const rule = (
  id: string,
  contractId: string,
  enabled: boolean,
  description?: string,
  effect: PolicyRule["effect"] = "allow",
): PolicyRule => ({
  id,
  contractId,
  effect,
  actionKind: "file_read",
  resource: `/ws/src/${id}/**`,
  description,
  enabled,
});

const proposed: SecurityContract = {
  id: "ctr_proposed",
  agentId: "agt_test",
  name: "Newer proposal",
  status: "proposed",
  defaultEffect: "deny",
  proposalSource: "template",
  rules: [],
  provenance: "simulated",
  createdAt: "2026-12-09T09:00:00Z",
  updatedAt: "2026-12-10T09:00:00Z",
};

const active: SecurityContract = {
  id: "ctr_active",
  agentId: "agt_test",
  name: "Older contract",
  status: "active",
  defaultEffect: "deny",
  rules: [rule("rul_one", "ctr_active", true, "Read the project"), rule("rul_two", "ctr_active", false), rule("rul_three", "ctr_active", true, undefined, "deny")],
  approvedAt: "2026-12-01T10:00:00Z",
  provenance: "mock",
  createdAt: "2026-12-01T09:00:00Z",
  updatedAt: "2026-12-01T10:00:00Z",
};

const WHOLE_CONSEQUENCE =
  "All rules stop allowing actions from the next request, and every active session using this contract is stopped. This cannot be undone here.";
const RULE_CONSEQUENCE = "File permission changes stop the session. Other changes apply from the next request.";

const fakeTransport = (overrides: Partial<Transport> = {}): Transport =>
  ({
    listContracts: vi.fn(async () => [proposed, active]),
    getWorkspace: vi.fn(async () => ({ workspaceRoot: "/ws/demo", provenance: "mock" as const })),
    revokePermissions: vi.fn(),
    ...overrides,
  }) as unknown as Transport;

const revokedCopy = (contract: SecurityContract, revokedRuleIds: string[]): RevokePermissionsResponse => ({
  contract: { ...contract, status: "revoked", rules: contract.rules.map((r) => ({ ...r, enabled: false })) },
  revokedRuleIds,
});

// Rendered inside <main> as App does, so the axe region rule sees a landmark.
const renderContracts = async (transport: Transport) => {
  render(
    <main>
      <Contracts transport={transport} />
    </main>,
  );
  await screen.findByRole("heading", { level: 2, name: "Newer proposal" });
};

/** Focuses the trigger, as a keyboard or pointer user would, then opens the dialog. */
const openDialog = async (triggerName: string) => {
  const trigger = screen.getByRole("button", { name: triggerName });
  trigger.focus();
  fireEvent.click(trigger);
  return screen.findByRole("alertdialog");
};

describe("Contracts list", () => {
  it("renders contracts in backend order with names, status text and provenance", async () => {
    await renderContracts(fakeTransport());

    const headings = screen.getAllByRole("heading", { level: 2 }).map((h) => h.textContent);
    expect(headings).toEqual(["Newer proposal", "Older contract"]);
    expect(screen.getByText("Active")).toBeTruthy();
    expect(screen.getByText("Simulated", { selector: ".badge" }).className).toBe("badge badge-mock");
    expect(screen.getByText("Mock data", { selector: ".badge" }).className).toBe("badge badge-mock");
    expect(screen.getByText("Source: Template")).toBeTruthy();
    expect(document.querySelector('time[datetime="2026-12-01T10:00:00Z"]')?.textContent).toBe(
      new Date("2026-12-01T10:00:00Z").toLocaleString(undefined, { dateStyle: "medium", timeStyle: "medium" }),
    );
  });

  it("says a proposed contract is not authorized and never calls it active", async () => {
    await renderContracts(fakeTransport());
    const proposedCard = screen.getByRole("heading", { level: 2, name: "Newer proposal" }).closest("li");
    expect(within(proposedCard as HTMLElement).getByText("Proposed — not authorized")).toBeTruthy();
    // The blast radius toggle is allowed; nothing that changes the contract is.
    expect(within(proposedCard as HTMLElement).queryByRole("button", { name: /revoke/i })).toBeNull();
  });

  it("lists each rule with its effect, action, resource and enabled state as text", async () => {
    await renderContracts(fakeTransport());
    const activeCard = screen.getByRole("heading", { level: 2, name: "Older contract" }).closest("li") as HTMLElement;
    const items = within(activeCard).getAllByRole("listitem");
    expect(items).toHaveLength(3);
    expect(items[0].textContent).toContain("Effect: allow, action: file_read, resource: /ws/src/rul_one/**, enabled");
    expect(items[0].textContent).toContain("Read the project");
    expect(items[1].textContent).toContain("disabled");
    expect(within(activeCard).queryAllByRole("button", { name: "Revoke rule /ws/src/rul_one/**" })).toHaveLength(1);
    // An enabled deny rule gets no revoke button: revoking it would widen access.
    expect(items[2].textContent).toContain("Effect: deny");
    expect(within(items[2]).queryByRole("button")).toBeNull();
  });

  it("drops a revoked contract from the list when the filter is active", async () => {
    const transport = fakeTransport({
      listContracts: vi.fn(async () => [active]),
      revokePermissions: vi.fn(async () => revokedCopy(active, ["rul_one"])),
    });
    render(
      <main>
        <Contracts transport={transport} />
      </main>,
    );
    fireEvent.change(await screen.findByLabelText("Status"), { target: { value: "active" } });
    await waitFor(() => expect(transport.listContracts).toHaveBeenLastCalledWith({ status: "active" }));
    await screen.findByRole("heading", { level: 2, name: "Older contract" });

    const dialog = await openDialog("Revoke contract Older contract");
    fireEvent.click(within(dialog).getByRole("button", { name: "Revoke" }));

    expect(await screen.findByText("Revoked 1 rule of Older contract. Status: revoked.")).toBeTruthy();
    await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
    expect(screen.queryByRole("heading", { level: 2, name: "Older contract" })).toBeNull();
  });

  it("filters by status through listContracts", async () => {
    const transport = fakeTransport();
    await renderContracts(transport);

    fireEvent.change(screen.getByLabelText("Status"), { target: { value: "active" } });

    await waitFor(() => expect(transport.listContracts).toHaveBeenLastCalledWith({ status: "active" }));
  });

  it("searches names and rules in the list, without asking the backend again", async () => {
    const transport = fakeTransport();
    await renderContracts(transport);
    const search = screen.getByLabelText("Search contracts and rules");
    const names = () => screen.queryAllByRole("heading", { level: 2 }).map((h) => h.textContent);
    fireEvent.change(search, { target: { value: "READ THE PROJECT" } });
    expect(names()).toEqual([active.name]);
    fireEvent.change(search, { target: { value: "nothing like this" } });
    expect(names()).toEqual([]);
    expect(screen.getByText("No contract matches your search.")).toBeTruthy();
    expect(transport.listContracts).toHaveBeenCalledTimes(1);
  });

  it("creating a contract resets the status filter to All, so the new contract is not hidden", async () => {
    const agent: Agent = {
      id: "agt_test",
      kind: "claude_code",
      displayName: "Demo agent",
      status: "configured",
      provenance: "simulated",
      createdAt: "2026-12-01T09:00:00Z",
      updatedAt: "2026-12-01T09:00:00Z",
    };
    const stored: SecurityContract[] = [proposed, active];
    const transport = fakeTransport({
      listContracts: vi.fn(async (req: ListContractsRequest = {}) =>
        req.status === undefined ? [...stored] : stored.filter((c) => c.status === req.status),
      ),
      listAgents: vi.fn(async () => [agent]),
      validateContract: vi.fn(async () => ({ valid: true, errors: [] })),
      createContract: vi.fn(async (req: CreateContractRequest): Promise<SecurityContract> => {
        const created: SecurityContract = { ...active, id: "ctr_created", agentId: req.agentId, name: "Fresh contract", status: "active", rules: [], updatedAt: "2026-12-22T09:00:00Z" };
        stored.unshift(created);
        return created;
      }),
    });
    await renderContracts(transport);
    fireEvent.change(screen.getByLabelText("Status"), { target: { value: "revoked" } });
    expect(await screen.findByText("No contracts with this status.")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "New contract" }));
    await screen.findByRole("option", { name: "Demo agent" });
    fireEvent.change(screen.getByLabelText("Name"), { target: { value: "Fresh contract" } });
    fireEvent.click(screen.getByRole("button", { name: "Add rule" }));
    fireEvent.change(screen.getByLabelText("Resource"), { target: { value: "/ws/src/**" } });
    const dialog = await openDialog("Create contract…");
    fireEvent.click(within(dialog).getByRole("button", { name: "Create" }));

    expect(await screen.findByRole("heading", { level: 2, name: "Fresh contract" })).toBeTruthy();
    expect((screen.getByLabelText("Status") as HTMLSelectElement).value).toBe("");
  });

  it("saves a contract's rules as a profile, and does not overwrite one with the same name", async () => {
    localStorage.clear();
    const transport = fakeTransport();
    await renderContracts(transport);
    const save = screen.getAllByRole("button", { name: /^Save as profile/ })[0]!;
    fireEvent.click(save);
    expect(await screen.findByText(/^Saved .* as a profile\./)).toBeTruthy();
    expect(JSON.parse(localStorage.getItem("sentinel-profiles") ?? "[]")).toHaveLength(1);
    fireEvent.click(save);
    expect((await screen.findByRole("alert")).textContent).toMatch(/^There is already a profile named/);
    localStorage.clear();
  });

  it("shows the empty state when there are no contracts", async () => {
    render(<Contracts transport={fakeTransport({ listContracts: vi.fn(async () => []) })} />);
    expect(await screen.findByText("No contracts yet.")).toBeTruthy();
  });

  it("shows the loading state until the list arrives", async () => {
    render(<Contracts transport={fakeTransport({ listContracts: () => new Promise<SecurityContract[]>(() => {}) })} />);
    expect(screen.getByText("Loading contracts…")).toBeTruthy();
  });

  it("shows the error code and backend message in an alert", async () => {
    const error: ErrorEnvelope = { code: "transport_unavailable", message: "The backend is down." };
    render(<Contracts transport={fakeTransport({ listContracts: () => Promise.reject(error) })} />);
    const alert = await screen.findByRole("alert");
    expect(alert.textContent).toBe("Error: transport_unavailable: The backend is down.");
  });
});

describe("Contract revoke", () => {
  it("opens a dialog that states the whole-contract consequence, and Cancel closes it without revoking", async () => {
    const transport = fakeTransport();
    await renderContracts(transport);

    const trigger = screen.getByRole("button", { name: "Revoke contract Older contract" });
    const dialog = await openDialog("Revoke contract Older contract");
    expect(within(dialog).getByText(WHOLE_CONSEQUENCE)).toBeTruthy();
    await waitFor(() => expect(dialog.contains(document.activeElement)).toBe(true));

    fireEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));

    await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
    expect(transport.revokePermissions).not.toHaveBeenCalled();
    await waitFor(() => expect(document.activeElement).toBe(trigger));
  });

  it("revokes the whole contract once and shows the backend's result and status", async () => {
    const transport = fakeTransport({
      revokePermissions: vi.fn(async () => revokedCopy(active, ["rul_one"])),
    });
    await renderContracts(transport);

    const dialog = await openDialog("Revoke contract Older contract");
    fireEvent.click(within(dialog).getByRole("button", { name: "Revoke" }));

    expect(await screen.findByText("Revoked 1 rule of Older contract. Status: revoked.")).toBeTruthy();
    await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
    expect(transport.revokePermissions).toHaveBeenCalledTimes(1);
    expect(transport.revokePermissions).toHaveBeenCalledWith({ contractId: "ctr_active" });
    const card = screen.getByRole("heading", { level: 2, name: "Older contract" }).closest("li") as HTMLElement;
    expect(within(card).getByText("Revoked")).toBeTruthy();
    expect(within(card).queryByRole("button", { name: "Revoke contract Older contract" })).toBeNull();
    // The trigger is gone, so focus lands on the result instead of <body>.
    await waitFor(() => expect(document.activeElement).toBe(screen.getByRole("status")));
  });

  it("opens the rule dialog with the rule consequence and revokes only that rule", async () => {
    const transport = fakeTransport({
      revokePermissions: vi.fn(async () => ({
        contract: { ...active, rules: [{ ...active.rules[0], enabled: false }, active.rules[1]] },
        revokedRuleIds: ["rul_one"],
      })),
    });
    await renderContracts(transport);

    const dialog = await openDialog("Revoke rule /ws/src/rul_one/**");
    expect(within(dialog).getByText(RULE_CONSEQUENCE)).toBeTruthy();
    fireEvent.click(within(dialog).getByRole("button", { name: "Revoke" }));

    expect(await screen.findByText("Revoked 1 rule of Older contract. Status: active.")).toBeTruthy();
    expect(transport.revokePermissions).toHaveBeenCalledWith({ contractId: "ctr_active", ruleIds: ["rul_one"] });
  });

  it("labels only the clicked revoke as busy and disables the others until it resolves", async () => {
    let finish!: (value: RevokePermissionsResponse) => void;
    const transport = fakeTransport({
      revokePermissions: vi.fn(() => new Promise<RevokePermissionsResponse>((resolve) => (finish = resolve))),
    });
    await renderContracts(transport);

    const dialog = await openDialog("Revoke rule /ws/src/rul_one/**");
    fireEvent.click(within(dialog).getByRole("button", { name: "Revoke" }));

    const other = await screen.findByRole("button", { name: "Revoke contract Older contract", hidden: true });
    expect((other as HTMLButtonElement).disabled).toBe(true);
    expect(screen.getAllByText("Revoking…").filter((el) => !dialog.contains(el))).toHaveLength(1);

    await act(async () => finish(revokedCopy(active, ["rul_one"])));
  });

  it("shows a backend rejection in an alert and leaves the contract unchanged", async () => {
    const transport = fakeTransport({
      revokePermissions: vi.fn(() =>
        Promise.reject({ code: "conflict", message: "contract is already revoked" } satisfies ErrorEnvelope),
      ),
    });
    await renderContracts(transport);

    const dialog = await openDialog("Revoke contract Older contract");
    fireEvent.click(within(dialog).getByRole("button", { name: "Revoke" }));

    const alert = await screen.findByRole("alert");
    expect(alert.textContent).toBe("Error: conflict: contract is already revoked");
    expect(screen.getByRole("status", { hidden: true }).textContent).toBe("");
    const card = screen.getByRole("heading", { level: 2, name: "Older contract" }).closest("li") as HTMLElement;
    expect(within(card).getByText("Active")).toBeTruthy();
  });

  it("shows no success text and disables the controls until the backend resolves", async () => {
    let resolveRevoke: (value: RevokePermissionsResponse) => void = () => {};
    const transport = fakeTransport({
      revokePermissions: vi.fn(() => new Promise<RevokePermissionsResponse>((resolve) => (resolveRevoke = resolve))),
    });
    await renderContracts(transport);

    const dialog = await openDialog("Revoke contract Older contract");
    fireEvent.click(within(dialog).getByRole("button", { name: "Revoke" }));

    expect(await within(dialog).findByRole("button", { name: "Revoking…" })).toHaveProperty("disabled", true);
    expect(within(dialog).getByRole("button", { name: "Cancel" }).getAttribute("aria-disabled")).toBe("true");
    expect(screen.getByRole("status", { hidden: true }).textContent).toBe("");

    resolveRevoke(revokedCopy(active, ["rul_one"]));
    expect(await screen.findByText("Revoked 1 rule of Older contract. Status: revoked.")).toBeTruthy();
  });

  it("passes an axe check on the loaded list and with the dialog open", async () => {
    await renderContracts(fakeTransport());
    await expectNoAxeViolations(document.body);

    await openDialog("Revoke contract Older contract");
    await expectNoAxeViolations(document.body);
  });
});

describe("Contract blast radius", () => {
  const cardOf = (name: string) => screen.getByRole("heading", { level: 2, name }).closest("li") as HTMLElement;
  const diffGraph = (targetContractId: string, baseContractId?: string): PermissionGraph => ({
    id: "grf_01J9Z3K8V0XQ7T5R2M4NGRF002",
    contractId: targetContractId,
    baseContractId: baseContractId ?? null,
    nodes: [
      { id: "action:file_read", kind: "action", label: "file_read", change: "added" },
      { id: "resource:/ws/src/**", kind: "resource", label: "/ws/src/**", change: "added" },
    ],
    edges: [{ from: "action:file_read", to: "resource:/ws/src/**", effect: "allow", change: "added" }],
    generatedAt: "2026-12-20T10:00:00Z",
    provenance: "mock",
  });

  it("toggles aria-expanded and loads the active contract's diff with its id only, once", async () => {
    const transport = fakeTransport({
      calculatePermissionDiff: vi.fn(async (req: { targetContractId: string }) => diffGraph(req.targetContractId)),
    });
    await renderContracts(transport);
    const card = cardOf("Older contract");

    const show = within(card).getByRole("button", { name: "Show blast radius" });
    expect(show.getAttribute("aria-expanded")).toBe("false");
    fireEvent.click(show);

    const hide = within(card).getByRole("button", { name: "Hide blast radius" });
    expect(hide.getAttribute("aria-expanded")).toBe("true");
    expect(document.getElementById(hide.getAttribute("aria-controls") ?? "")).not.toBeNull();
    expect(await within(card).findByText("No base contract: every permission is listed as added.")).toBeTruthy();
    expect(transport.calculatePermissionDiff).toHaveBeenCalledTimes(1);
    expect(transport.calculatePermissionDiff).toHaveBeenCalledWith({ targetContractId: "ctr_active" });
    expect(within(card).getByRole("heading", { level: 3, name: "Added (1)" })).toBeTruthy();

    // Closing and reopening uses the cached graph.
    fireEvent.click(hide);
    fireEvent.click(within(card).getByRole("button", { name: "Show blast radius" }));
    await within(card).findByRole("heading", { level: 3, name: "Added (1)" });
    expect(transport.calculatePermissionDiff).toHaveBeenCalledTimes(1);
  });

  it("compares a proposal with the active contract of its agent", async () => {
    const transport = fakeTransport({
      calculatePermissionDiff: vi.fn(async (req: { targetContractId: string; baseContractId?: string }) =>
        diffGraph(req.targetContractId, req.baseContractId),
      ),
    });
    await renderContracts(transport);
    const card = cardOf("Newer proposal");

    fireEvent.click(within(card).getByRole("button", { name: "Show blast radius" }));

    expect(await within(card).findByText("Compared with Older contract (active).")).toBeTruthy();
    expect(transport.listContracts).toHaveBeenCalledWith({ agentId: "agt_test", status: "active" });
    expect(transport.calculatePermissionDiff).toHaveBeenCalledWith({
      targetContractId: "ctr_proposed",
      baseContractId: "ctr_active",
    });
  });

  it("lists a proposal as all added when its agent has no active contract", async () => {
    const transport = fakeTransport({
      listContracts: vi.fn(async (req?: ListContractsRequest) => (req?.status === "active" ? [] : [proposed])),
      calculatePermissionDiff: vi.fn(async (req: { targetContractId: string }) => diffGraph(req.targetContractId)),
    });
    await renderContracts(transport);
    const card = cardOf("Newer proposal");

    fireEvent.click(within(card).getByRole("button", { name: "Show blast radius" }));

    expect(await within(card).findByText("No base contract: every permission is listed as added.")).toBeTruthy();
    expect(transport.calculatePermissionDiff).toHaveBeenCalledWith({ targetContractId: "ctr_proposed" });
  });

  it("shows the error code and message inside the panel when the diff fails", async () => {
    const error: ErrorEnvelope = { code: "transport_unavailable", message: "The backend is down." };
    const transport = fakeTransport({
      calculatePermissionDiff: vi.fn(async () => Promise.reject(error)),
    });
    await renderContracts(transport);
    const card = cardOf("Older contract");

    fireEvent.click(within(card).getByRole("button", { name: "Show blast radius" }));

    const alert = await within(card).findByRole("alert");
    expect(alert.textContent).toBe("Error: transport_unavailable: The backend is down.");
  });

  it("loads the diff again after a revoke, because the cached one is stale", async () => {
    const transport = fakeTransport({
      revokePermissions: vi.fn(async () => revokedCopy(active, ["rul_one"])),
      calculatePermissionDiff: vi.fn(async (req: { targetContractId: string }) => diffGraph(req.targetContractId)),
    });
    await renderContracts(transport);
    const card = cardOf("Older contract");
    fireEvent.click(within(card).getByRole("button", { name: "Show blast radius" }));
    await within(card).findByRole("heading", { level: 3, name: "Added (1)" });

    const dialog = await openDialog("Revoke contract Older contract");
    fireEvent.click(within(dialog).getByRole("button", { name: "Revoke" }));
    await screen.findByText("Revoked 1 rule of Older contract. Status: revoked.");

    await waitFor(() => expect(transport.calculatePermissionDiff).toHaveBeenCalledTimes(2));
  });

  it("shows an Added group for an active contract with the real MockTransport", async () => {
    render(
      <main>
        <Contracts transport={new MockTransport()} />
      </main>,
    );
    await screen.findByRole("heading", { level: 2, name: "Demo workspace contract" });
    const card = cardOf("Demo workspace contract");

    fireEvent.click(within(card).getByRole("button", { name: "Show blast radius" }));

    expect(await within(card).findByRole("heading", { level: 3, name: "Added (6)" })).toBeTruthy();
    expect(within(card).getByText("No base contract: every permission is listed as added.")).toBeTruthy();
    expect(within(card.querySelector(".blast-radius") as HTMLElement).getByText("Mock data", { selector: ".badge" })).toBeTruthy();
  });
});

describe("Contracts while hidden", () => {
  it("reads the contracts again on return, so rules added elsewhere show up", async () => {
    const transport = new MockTransport();
    const { rerender } = render(<Contracts transport={transport} />);
    await screen.findByText("Demo workspace contract");
    rerender(<Contracts transport={transport} visible={false} />);
    const report = await transport.runSafetyDrill();
    const gap = report.results.find((r) => r.effect === "allow")!;
    await transport.tightenContract({ contractId: report.contractId, attackIds: [gap.attackId] });
    expect(screen.queryByText(gap.fixes[0].resource)).toBeNull();
    rerender(<Contracts transport={transport} visible />);
    expect(await screen.findByText(gap.fixes[0].resource)).toBeTruthy();
  });
});

describe("Contract draft with AI", () => {
  // Synthetic fixtures for the draft screen's status and agent calls.
  const draftAgent: Agent = {
    id: "agt_test",
    kind: "claude_code",
    displayName: "Demo agent",
    status: "configured",
    provenance: "simulated",
    createdAt: "2026-12-01T09:00:00Z",
    updatedAt: "2026-12-01T09:00:00Z",
  };
  const draftFakes: Partial<Transport> = {
    listAgents: vi.fn(async (): Promise<Agent[]> => [draftAgent]),
    listAiAccounts: vi.fn(async (): Promise<AiAccountStatus[]> => []),
    getCloudModelStatus: vi.fn(async () => []),
    getLocalModelStatus: vi.fn(
      async (): Promise<LocalModelStatus> => ({
        provider: "ollama",
        state: "disabled",
        endpoint: "http://127.0.0.1:11434",
        authority: "advisory",
        lastCheckedAt: "2026-12-20T09:00:00Z",
        provenance: "simulated",
      }),
    ),
  };

  it("Draft with AI opens the screen, and Cancel returns focus there and reloads the list", async () => {
    const transport = fakeTransport(draftFakes);
    await renderContracts(transport);

    fireEvent.click(screen.getByRole("button", { name: "Draft with AI" }));
    expect(await screen.findByRole("heading", { level: 2, name: "Draft with AI" })).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));

    expect(await screen.findByRole("heading", { level: 2, name: "Newer proposal" })).toBeTruthy();
    await waitFor(() => expect(document.activeElement).toBe(screen.getByRole("button", { name: "Draft with AI" })));
    // Once when the screen loads, once after the cancel.
    expect(transport.listContracts).toHaveBeenCalledTimes(2);
  });

  it("creating a drafted contract reloads the list, so the previous active contract shows as superseded", async () => {
    // Stateful like the backend: a create supersedes the active contract of the same agent.
    const stored: SecurityContract[] = [proposed, active];
    const transport = fakeTransport({
      ...draftFakes,
      listContracts: vi.fn(async () => [...stored]),
      generateProposedContract: vi.fn(async (): Promise<SecurityContract> => {
        const draft: SecurityContract = { ...proposed, id: "ctr_draft", name: "Drafted contract", intent: "Read the project", proposalSource: "template", rules: [] };
        stored.unshift(draft);
        return draft;
      }),
      validateContract: vi.fn(async () => ({ valid: true, errors: [] })),
      createContract: vi.fn(async (req: CreateContractRequest): Promise<SecurityContract> => {
        stored.forEach((c, i) => {
          if (c.status === "active" && c.agentId === req.agentId) stored[i] = { ...c, status: "superseded" };
        });
        const created: SecurityContract = {
          id: "ctr_created",
          agentId: req.agentId,
          name: req.name,
          status: "active",
          defaultEffect: "deny",
          rules: [],
          approvedAt: "2026-12-20T10:00:00Z",
          provenance: "mock",
          createdAt: "2026-12-20T10:00:00Z",
          updatedAt: "2026-12-20T10:00:00Z",
        };
        stored.unshift(created);
        return created;
      }),
    });
    await renderContracts(transport);

    fireEvent.click(screen.getByRole("button", { name: "Draft with AI" }));
    await screen.findByRole("heading", { level: 2, name: "Draft with AI" });
    await screen.findByRole("option", { name: "Demo agent" });
    await waitFor(() => expect(screen.queryByText("Checking…")).toBeNull());
    fireEvent.change(screen.getByLabelText("Describe the task"), { target: { value: "Read the project" } });
    fireEvent.click(screen.getByRole("radio", { name: "Built-in template (no AI)" }));
    fireEvent.click(screen.getByRole("button", { name: "Draft contract" }));
    await screen.findByRole("heading", { level: 3, name: "Template suggestion: Drafted contract" });

    fireEvent.click(screen.getByRole("button", { name: "Create contract…" }));
    fireEvent.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Create" }));

    expect(await screen.findByText("Created Drafted contract. Status: active.")).toBeTruthy();
    // The reload is async, and the dialog's aria-hiding can clear a moment after the notice appears.
    const older = (await screen.findByRole("heading", { level: 2, name: "Older contract" })).closest("li") as HTMLElement;
    await waitFor(() => expect(within(older).getByText("Superseded")).toBeTruthy());
  });
});

describe("Contract unused rules", () => {
  const cardOf = (name: string) => screen.getByRole("heading", { level: 2, name }).closest("li") as HTMLElement;
  // Only enabled allow rules are counted. The disabled allow rule and the deny rule are never sent for removal.
  const usageContract: SecurityContract = {
    ...active,
    rules: [
      rule("rul_used", "ctr_active", true, "Read the project"),
      rule("rul_unused", "ctr_active", true, "Read the notes"),
      rule("rul_off", "ctr_active", false),
      rule("rul_deny", "ctr_active", true, undefined, "deny"),
    ],
  };
  const usage = (usedRuleIds: string[], allowedActions = 5): RuleUsage => ({
    contractId: "ctr_active",
    allowedActions,
    usedRuleIds,
    provenance: "mock",
  });
  const usageTransport = (result: RuleUsage, extra: Partial<Transport> = {}) =>
    fakeTransport({
      listContracts: vi.fn(async () => [proposed, usageContract]),
      getRuleUsage: vi.fn(async () => result),
      ...extra,
    });

  it("offers Find unused rules on the active contract only, and loads nothing until it is pressed", async () => {
    const transport = usageTransport(usage([]));
    await renderContracts(transport);

    expect(within(cardOf("Newer proposal")).queryByRole("button", { name: "Find unused rules" })).toBeNull();
    expect(within(cardOf("Older contract")).getByRole("button", { name: "Find unused rules" })).toBeTruthy();
    expect(transport.getRuleUsage).not.toHaveBeenCalled();
  });

  it("says there is nothing to compare when Claude has not used the contract, with no remove control", async () => {
    const transport = usageTransport(usage([], 0));
    await renderContracts(transport);
    const card = cardOf("Older contract");

    fireEvent.click(within(card).getByRole("button", { name: "Find unused rules" }));

    expect(await within(card).findByText("Claude hasn't used this contract yet, so there is nothing to compare.")).toBeTruthy();
    expect(within(card).queryByRole("button", { name: /Remove/ })).toBeNull();
    expect(transport.getRuleUsage).toHaveBeenCalledWith({ contractId: "ctr_active" });
  });

  it("counts only enabled allow rules that Claude used, and lists the unused ones", async () => {
    // rul_deny is in usedRuleIds, but it is a deny rule, so it is not one of the things the contract allowed.
    await renderContracts(usageTransport(usage(["rul_used", "rul_deny"])));
    const card = cardOf("Older contract");

    fireEvent.click(within(card).getByRole("button", { name: "Find unused rules" }));

    expect(await within(card).findByText("You allowed 2 things. Claude used 1 of them in 5 allowed actions.")).toBeTruthy();
    const usageBox = card.querySelector(".rule-usage") as HTMLElement;
    expect(within(usageBox).getByText("Mock data", { selector: ".badge" })).toBeTruthy();
    const items = within(usageBox).getAllByRole("listitem");
    expect(items).toHaveLength(1);
    expect(items[0].textContent).toContain("action: file_read, resource: /ws/src/rul_unused/**");
    expect(items[0].textContent).toContain("Read the notes");
    expect(usageBox.textContent).not.toContain("rul_off");
    expect(within(card).getByRole("button", { name: "Remove 1 unused rule…" })).toBeTruthy();
  });

  it("removes only the unused enabled allow rule in one revoke call, then drops the usage result", async () => {
    const transport = usageTransport(usage(["rul_used", "rul_deny"]), {
      revokePermissions: vi.fn(async () => ({ contract: usageContract, revokedRuleIds: ["rul_unused"] })),
    });
    await renderContracts(transport);
    const card = cardOf("Older contract");
    fireEvent.click(within(card).getByRole("button", { name: "Find unused rules" }));
    await within(card).findByText("You allowed 2 things. Claude used 1 of them in 5 allowed actions.");

    const dialog = await openDialog("Remove 1 unused rule…");
    expect(
      within(dialog).getByText(
        "Removing file access stops the session. Other changes apply from the next request. This can't be undone here.",
      ),
    ).toBeTruthy();
    fireEvent.click(within(dialog).getByRole("button", { name: "Remove" }));

    expect(await screen.findByText("Revoked 1 rule of Older contract. Status: active.")).toBeTruthy();
    await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
    expect(transport.revokePermissions).toHaveBeenCalledTimes(1);
    expect(transport.revokePermissions).toHaveBeenCalledWith({ contractId: "ctr_active", ruleIds: ["rul_unused"] });
    // The contract changed, so the old usage result is gone and must be checked again.
    expect(within(card).queryByText(/You allowed/)).toBeNull();
    expect(within(card).getByRole("button", { name: "Find unused rules" })).toBeTruthy();
    expect(transport.getRuleUsage).toHaveBeenCalledTimes(1);
  });

  it("a bulk remove marks only its own control busy, and the single-rule button is not labelled Revoking", async () => {
    let finish!: (value: RevokePermissionsResponse) => void;
    const transport = usageTransport(usage(["rul_used"]), {
      revokePermissions: vi.fn(() => new Promise<RevokePermissionsResponse>((resolve) => (finish = resolve))),
    });
    await renderContracts(transport);
    const card = cardOf("Older contract");
    fireEvent.click(within(card).getByRole("button", { name: "Find unused rules" }));
    await within(card).findByText("You allowed 2 things. Claude used 1 of them in 5 allowed actions.");

    const dialog = await openDialog("Remove 1 unused rule…");
    fireEvent.click(within(dialog).getByRole("button", { name: "Remove" }));

    // The open dialog hides the rest of the page from role queries, so the other controls are found with hidden: true.
    const single = await within(card).findByRole("button", { name: "Revoke rule /ws/src/rul_unused/**", hidden: true });
    expect((single as HTMLButtonElement).disabled).toBe(true);
    expect(single.textContent).toBe("Revoke rule…");
    expect(within(card).getAllByText("Removing…").filter((el) => !dialog.contains(el))).toHaveLength(1);

    await act(async () => finish({ contract: usageContract, revokedRuleIds: ["rul_unused"] }));
  });

  it("says every rule that allows something was used, with no remove control", async () => {
    await renderContracts(usageTransport(usage(["rul_used", "rul_unused"])));
    const card = cardOf("Older contract");

    fireEvent.click(within(card).getByRole("button", { name: "Find unused rules" }));

    expect(await within(card).findByText("Claude used every rule that allows something.")).toBeTruthy();
    expect(within(card).queryByRole("button", { name: /Remove/ })).toBeNull();
  });

  it("shows a usage error in an alert and keeps the button to try again", async () => {
    const error: ErrorEnvelope = { code: "not_found", message: "contract not found" };
    await renderContracts(usageTransport(usage([]), { getRuleUsage: vi.fn(() => Promise.reject(error)) }));
    const card = cardOf("Older contract");

    fireEvent.click(within(card).getByRole("button", { name: "Find unused rules" }));

    expect((await within(card).findByRole("alert")).textContent).toBe("Error: not_found: contract not found");
    expect(within(card).getByRole("button", { name: "Find unused rules" })).toBeTruthy();
  });

  it("gives focus to the usage section when the result replaces the button that had it", async () => {
    let finish!: (value: RuleUsage) => void;
    const getRuleUsage = vi.fn(() => new Promise<RuleUsage>((resolve) => (finish = resolve)));
    await renderContracts(usageTransport(usage([]), { getRuleUsage }));
    const card = cardOf("Older contract");
    fireEvent.click(within(card).getByRole("button", { name: "Find unused rules" }));
    // A browser drops focus from a disabled button; jsdom does not, so body holds focus here as it would there.
    expect(document.activeElement).toBe(document.body);

    await act(async () => finish(usage(["rul_used"])));

    expect(document.activeElement).toBe(within(card).getByText(/^You allowed/).closest(".rule-usage"));
  });

  it("passes an axe check with the usage result and the remove dialog open", async () => {
    await renderContracts(usageTransport(usage(["rul_used"])));
    fireEvent.click(within(cardOf("Older contract")).getByRole("button", { name: "Find unused rules" }));
    await screen.findByText("You allowed 2 things. Claude used 1 of them in 5 allowed actions.");
    await expectNoAxeViolations(document.body);

    await openDialog("Remove 1 unused rule…");
    await expectNoAxeViolations(document.body);
  });
});
