// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import type {
  Agent,
  AiAccountProvider,
  AiAccountState,
  AiAccountStatus,
  CloudModelStatus,
  CreateContractRequest,
  ErrorEnvelope,
  LocalModelState,
  LocalModelStatus,
  PermissionGraph,
  SecurityContract,
  Transport,
} from "@sentinel/shared-types";
import { afterEach, describe, expect, it, vi } from "vitest";
import { expectNoAxeViolations } from "../test/axe";
import { DraftContract } from "./DraftContract";

afterEach(cleanup);

// Synthetic fixtures only.
const agent: Agent = {
  id: "agt_one",
  kind: "claude_code",
  displayName: "Demo agent one",
  status: "configured",
  provenance: "simulated",
  createdAt: "2026-12-01T09:00:00Z",
  updatedAt: "2026-12-01T09:00:00Z",
};

const active: SecurityContract = {
  id: "ctr_active",
  agentId: "agt_one",
  name: "Older contract",
  status: "active",
  defaultEffect: "deny",
  rules: [],
  approvedAt: "2026-12-01T10:00:00Z",
  provenance: "mock",
  createdAt: "2026-12-01T09:00:00Z",
  updatedAt: "2026-12-01T10:00:00Z",
};

const draftContract = (overrides: Partial<SecurityContract> = {}): SecurityContract => ({
  id: "ctr_draft",
  agentId: "agt_one",
  name: "Drafted contract",
  status: "proposed",
  defaultEffect: "deny",
  proposalSource: "claude_code",
  intent: "Read the project",
  rules: [
    {
      id: "rul_draft",
      contractId: "ctr_draft",
      effect: "allow",
      actionKind: "file_read",
      resource: "/ws/src/**",
      enabled: true,
    },
  ],
  provenance: "simulated",
  createdAt: "2026-12-20T09:00:00Z",
  updatedAt: "2026-12-20T09:00:00Z",
  ...overrides,
});

const account = (provider: AiAccountProvider, state: AiAccountState): AiAccountStatus => ({
  provider,
  state,
  lastCheckedAt: "2026-12-20T09:00:00Z",
  provenance: "simulated",
});

const localModel = (state: LocalModelState, modelName?: string): LocalModelStatus => ({
  provider: "ollama",
  state,
  endpoint: "http://127.0.0.1:11434",
  modelName,
  authority: "advisory",
  lastCheckedAt: "2026-12-20T09:00:00Z",
  provenance: "simulated",
});

const graph = (targetContractId: string, baseContractId?: string): PermissionGraph => ({
  id: "grf_01J9Z3K8V0XQ7T5R2M4NGRF003",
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

const CLAUDE_CONSENT = "Send this task description and the workspace path to Anthropic (Claude Code)";
const CODEX_CONSENT = "Send this task description and the workspace path to OpenAI (Codex)";

const fakeTransport = (overrides: Partial<Transport> = {}): Transport =>
  ({
    listAgents: vi.fn(async () => [agent]),
    listAiAccounts: vi.fn(async () => [account("claude_code", "ready"), account("codex", "ready")]),
    getCloudModelStatus: vi.fn(async () => []),
    getLocalModelStatus: vi.fn(async () => localModel("ready", "synthetic-model")),
    listContracts: vi.fn(async () => [active]),
    generateProposedContract: vi.fn(async () => draftContract()),
    calculatePermissionDiff: vi.fn(async (req: { targetContractId: string; baseContractId?: string }) =>
      graph(req.targetContractId, req.baseContractId),
    ),
    validateContract: vi.fn(async () => ({ valid: true, errors: [] })),
    createContract: vi.fn(
      async (req: CreateContractRequest): Promise<SecurityContract> => ({
        ...draftContract(),
        id: "ctr_created",
        agentId: req.agentId,
        name: `${req.name} (saved)`,
        status: "active",
        approvedAt: "2026-12-20T10:00:00Z",
      }),
    ),
    ...overrides,
  }) as unknown as Transport;

const renderDraft = async (
  transport: Transport,
  props: { onCreated?: (contract: SecurityContract) => void; onCancel?: () => void } = {},
) => {
  const onCreated = props.onCreated ?? vi.fn();
  const onCancel = props.onCancel ?? vi.fn();
  const view = render(
    <main>
      <DraftContract transport={transport} onCreated={onCreated} onCancel={onCancel} />
    </main>,
  );
  // Wait until the agent list and both status checks have answered.
  await screen.findByRole("option", { name: "Demo agent one" });
  await waitFor(() => expect(screen.queryByText("Checking…")).toBeNull());
  return { ...view, onCreated, onCancel };
};

// Reads the text a control points at with aria-describedby.
const described = (el: HTMLElement): string | null | undefined =>
  document.getElementById(el.getAttribute("aria-describedby") ?? "")?.textContent;
const radio = (name: string) => screen.getByRole("radio", { name }) as HTMLInputElement;
const pick = (name: string) => fireEvent.click(radio(name));
const typeTask = (value = "Synthetic task") =>
  fireEvent.change(screen.getByLabelText("Describe the task"), { target: { value } });
const draftButton = () => screen.getByRole("button", { name: "Draft contract" });
const suggestionCard = (name: string) =>
  screen.getByRole("heading", { level: 3, name }).closest(".contract") as HTMLElement;

/** Opens the confirm dialog from its trigger, focusing the trigger first as a keyboard or pointer user would. */
const openCreate = async () => {
  const trigger = screen.getByRole("button", { name: "Create contract…" });
  trigger.focus();
  fireEvent.click(trigger);
  return screen.findByRole("alertdialog");
};

/** Picks an engine that needs consent, ticks it, enters a task and drafts. */
const draftWithClaude = async () => {
  pick("Claude Code");
  fireEvent.click(screen.getByRole("checkbox", { name: CLAUDE_CONSENT }));
  typeTask();
  fireEvent.click(draftButton());
  await screen.findByRole("heading", { level: 3, name: "AI suggestion: Drafted contract" });
};

describe("Draft with AI: choosing who drafts", () => {
  it("preselects the first agent, selects no engine, and keeps Draft disabled until there is a task", async () => {
    const { container } = await renderDraft(fakeTransport());

    expect((screen.getByLabelText("Agent") as HTMLSelectElement).value).toBe("agt_one");
    for (const name of ["Claude Code", "Codex", "Local model", "Built-in template (no AI)"]) {
      expect(radio(name).checked).toBe(false);
    }
    expect(screen.queryByRole("checkbox")).toBeNull();
    expect(container.querySelector('input[type="password"]')).toBeNull();

    pick("Built-in template (no AI)");
    expect(draftButton().hasAttribute("disabled")).toBe(true);
    typeTask("   ");
    expect(draftButton().hasAttribute("disabled")).toBe(true);
    typeTask();
    expect(draftButton().hasAttribute("disabled")).toBe(false);
  });

  it("shows an agent load failure in an alert and keeps Draft disabled", async () => {
    const error: ErrorEnvelope = { code: "transport_unavailable", message: "The backend is down." };
    render(
      <main>
        <DraftContract transport={fakeTransport({ listAgents: vi.fn(() => Promise.reject(error)) })} onCreated={vi.fn()} onCancel={vi.fn()} />
      </main>,
    );
    expect((await screen.findByRole("alert")).textContent).toBe("Error: transport_unavailable: The backend is down.");
    pick("Built-in template (no AI)");
    typeTask();
    expect(draftButton().hasAttribute("disabled")).toBe(true);
    expect(described(draftButton())).toBe("No agent is available to draft with.");
  });

  it("says when no agents are registered", async () => {
    render(
      <main>
        <DraftContract transport={fakeTransport({ listAgents: vi.fn(async () => []) })} onCreated={vi.fn()} onCancel={vi.fn()} />
      </main>,
    );
    expect(await screen.findByText("No agents registered.")).toBeTruthy();
  });

  it("disables signed out, not installed and not available engines, with the text linked to each", async () => {
    await renderDraft(
      fakeTransport({
        listAiAccounts: vi.fn(async () => [account("claude_code", "signed_out"), account("codex", "not_installed")]),
        getLocalModelStatus: vi.fn(async () => localModel("disabled")),
      }),
    );

    expect(radio("Claude Code").disabled).toBe(true);
    expect(described(radio("Claude Code"))).toBe("Not signed in. Sign in inside Claude Code, then check again.");
    expect(radio("Codex").disabled).toBe(true);
    expect(described(radio("Codex"))).toBe("Not installed. Install and sign in to Codex, then check again.");
    expect(radio("Local model").disabled).toBe(true);
    expect(described(radio("Local model"))).toBe("Not set up. Go to Settings to turn it on.");
    expect(radio("Built-in template (no AI)").disabled).toBe(false);
    expect(described(radio("Built-in template (no AI)"))).toBe("Makes a simple starting point without AI.");
  });

  it("treats an error state and an unknown state as not selectable, with the error text", async () => {
    await renderDraft(
      fakeTransport({
        listAiAccounts: vi.fn(async () => [account("claude_code", "error"), account("codex", "weird" as unknown as AiAccountState)]),
      }),
    );

    for (const name of ["Claude Code", "Codex"]) {
      expect(radio(name).disabled).toBe(true);
      expect(described(radio(name))).toBe("Could not check. Try again.");
    }
  });

  it("shows a failed account check as an error and leaves the local model usable", async () => {
    await renderDraft(fakeTransport({ listAiAccounts: vi.fn(() => Promise.reject({ code: "internal", message: "x" })) }));

    expect(radio("Claude Code").disabled).toBe(true);
    expect(described(radio("Claude Code"))).toBe("Could not check. Try again.");
    expect(radio("Codex").disabled).toBe(true);
    expect(radio("Local model").disabled).toBe(false);
    expect(described(radio("Local model"))).toBe("Ready: synthetic-model. Runs on this computer.");
  });

  it("shows a failed local check as an error and leaves the accounts usable", async () => {
    await renderDraft(fakeTransport({ getLocalModelStatus: vi.fn(() => Promise.reject({ code: "internal", message: "x" })) }));

    expect(radio("Local model").disabled).toBe(true);
    expect(described(radio("Local model"))).toBe("Could not check. Try again.");
    expect(radio("Claude Code").disabled).toBe(false);
    expect(described(radio("Claude Code"))).toBe("Ready. Uses your existing sign-in.");
  });

  it("does not hold up a usable engine while the other check is still running", async () => {
    render(
      <main>
        <DraftContract
          transport={fakeTransport({ listAiAccounts: vi.fn(() => new Promise<AiAccountStatus[]>(() => {})) })}
          onCreated={vi.fn()}
          onCancel={vi.fn()}
        />
      </main>,
    );
    await screen.findByRole("option", { name: "Demo agent one" });
    await waitFor(() => expect(radio("Local model").disabled).toBe(false));
    expect(described(radio("Claude Code"))).toBe("Checking…");
    expect(radio("Claude Code").disabled).toBe(true);
    expect(radio("Local model").disabled).toBe(false);
  });

  it("Check again picks up a new sign-in", async () => {
    const transport = fakeTransport({
      listAiAccounts: vi
        .fn()
        .mockResolvedValueOnce([account("claude_code", "signed_out"), account("codex", "ready")])
        .mockResolvedValueOnce([account("claude_code", "ready"), account("codex", "ready")]),
    });
    await renderDraft(transport);
    expect(radio("Claude Code").disabled).toBe(true);

    fireEvent.click(screen.getByRole("button", { name: "Check again" }));

    await waitFor(() => expect(radio("Claude Code").disabled).toBe(false));
    expect(described(radio("Claude Code"))).toBe("Ready. Uses your existing sign-in.");
    expect(transport.listAiAccounts).toHaveBeenCalledTimes(2);
    expect(transport.getLocalModelStatus).toHaveBeenCalledTimes(2);
  });

  it("Check again makes the chosen engine unusable when it is no longer ready", async () => {
    const transport = fakeTransport({
      listAiAccounts: vi
        .fn()
        .mockResolvedValueOnce([account("claude_code", "ready"), account("codex", "ready")])
        .mockResolvedValueOnce([account("claude_code", "ready"), account("codex", "signed_out")]),
    });
    await renderDraft(transport);
    pick("Codex");
    expect(screen.getByRole("checkbox", { name: CODEX_CONSENT })).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "Check again" }));

    await waitFor(() => expect(radio("Codex").disabled).toBe(true));
    expect(radio("Codex").checked).toBe(false);
    expect(described(radio("Codex"))).toBe("Not signed in. Sign in inside Codex, then check again.");
    expect(screen.queryByRole("checkbox")).toBeNull();
    typeTask();
    expect(draftButton().hasAttribute("disabled")).toBe(true);
  });
});

describe("Draft with AI: what is missing", () => {
  it("names the first missing item in form order, and says nothing once Draft is ready", async () => {
    await renderDraft(fakeTransport());
    expect(described(draftButton())).toBe("Describe the task first.");

    typeTask();
    expect(described(draftButton())).toBe("Choose who drafts it.");

    pick("Claude Code");
    expect(described(draftButton())).toBe("Tick the consent box to draft.");

    fireEvent.click(screen.getByRole("checkbox", { name: CLAUDE_CONSENT }));
    expect(draftButton().hasAttribute("disabled")).toBe(false);
    expect(draftButton().hasAttribute("aria-describedby")).toBe(false);
    expect(screen.queryByText(/^Tick the consent box/)).toBeNull();
  });

  it("says the agent list is still loading", () => {
    render(
      <main>
        <DraftContract
          transport={fakeTransport({ listAgents: vi.fn(() => new Promise<Agent[]>(() => {})) })}
          onCreated={vi.fn()}
          onCancel={vi.fn()}
        />
      </main>,
    );
    expect(described(draftButton())).toBe("Wait for the agent list to load.");
  });

  it("says the chosen engine's check is running again after Check again", async () => {
    const transport = fakeTransport({
      listAiAccounts: vi
        .fn<Transport["listAiAccounts"]>()
        .mockResolvedValueOnce([account("claude_code", "ready"), account("codex", "ready")])
        .mockReturnValueOnce(new Promise(() => {})),
    });
    await renderDraft(transport);
    pick("Claude Code");
    fireEvent.click(screen.getByRole("checkbox", { name: CLAUDE_CONSENT }));
    typeTask();
    expect(draftButton().hasAttribute("disabled")).toBe(false);

    fireEvent.click(screen.getByRole("button", { name: "Check again" }));
    expect(described(draftButton())).toBe("Wait for the check to finish.");
  });

  it("after a failed draft, says the consent box has to be ticked again", async () => {
    const transport = fakeTransport({
      generateProposedContract: vi.fn(() => Promise.reject({ code: "transport_unavailable", message: "down" } satisfies ErrorEnvelope)),
    });
    await renderDraft(transport);
    pick("Claude Code");
    fireEvent.click(screen.getByRole("checkbox", { name: CLAUDE_CONSENT }));
    typeTask();
    fireEvent.click(draftButton());

    await screen.findByRole("alert");
    expect(draftButton().hasAttribute("disabled")).toBe(true);
    expect(described(draftButton())).toBe("Tick the consent box to draft.");
  });
});

describe("Draft with AI: consent", () => {
  it("Claude Code: Draft waits for consent, then sends the exact request with consent", async () => {
    const transport = fakeTransport();
    await renderDraft(transport);
    pick("Claude Code");
    const consent = screen.getByRole("checkbox", { name: CLAUDE_CONSENT }) as HTMLInputElement;
    expect(document.getElementById(consent.getAttribute("aria-describedby") ?? "")?.textContent).toBe("Asked for every draft.");
    typeTask();
    expect(draftButton().hasAttribute("disabled")).toBe(true);

    fireEvent.click(consent);
    expect(draftButton().hasAttribute("disabled")).toBe(false);
    fireEvent.click(draftButton());

    await screen.findByRole("heading", { level: 3, name: "AI suggestion: Drafted contract" });
    expect(transport.generateProposedContract).toHaveBeenCalledTimes(1);
    expect(transport.generateProposedContract).toHaveBeenCalledWith({
      agentId: "agt_one",
      intent: "Synthetic task",
      engine: "claude_code",
      consentToSendIntent: true,
    });
  });

  it("Codex: Draft waits for consent, then sends the exact request with consent", async () => {
    const transport = fakeTransport();
    await renderDraft(transport);
    pick("Codex");
    typeTask();
    expect(draftButton().hasAttribute("disabled")).toBe(true);

    fireEvent.click(screen.getByRole("checkbox", { name: CODEX_CONSENT }));
    fireEvent.click(draftButton());

    await screen.findByRole("heading", { level: 3, name: "AI suggestion: Drafted contract" });
    expect(transport.generateProposedContract).toHaveBeenCalledWith({
      agentId: "agt_one",
      intent: "Synthetic task",
      engine: "codex",
      consentToSendIntent: true,
    });
  });

  it("Codex: names OpenAI and says it also sends the global AGENTS.md", async () => {
    await renderDraft(fakeTransport());
    pick("Codex");

    const consent = screen.getByRole("checkbox", { name: CODEX_CONSENT });
    const hint = described(consent as HTMLElement);
    expect(hint).toBe("Asked for every draft. Codex also sends your own global AGENTS.md.");
  });

  it("template: no consent box, and the request carries no consent", async () => {
    const transport = fakeTransport({
      generateProposedContract: vi.fn(async () => draftContract({ proposalSource: "template" })),
    });
    await renderDraft(transport);
    pick("Built-in template (no AI)");
    expect(screen.queryByRole("checkbox")).toBeNull();

    typeTask();
    fireEvent.click(draftButton());

    await screen.findByRole("heading", { level: 3, name: "Template suggestion: Drafted contract" });
    expect(transport.generateProposedContract).toHaveBeenCalledWith({
      agentId: "agt_one",
      intent: "Synthetic task",
      engine: "template",
    });
    const sent = vi.mocked(transport.generateProposedContract).mock.calls[0][0];
    expect(sent).not.toHaveProperty("consentToSendIntent");
  });

  it("unticks consent after a successful draft", async () => {
    await renderDraft(fakeTransport());
    await draftWithClaude();

    const consent = screen.getByRole("checkbox", { name: CLAUDE_CONSENT }) as HTMLInputElement;
    expect(consent.checked).toBe(false);
    expect(draftButton().hasAttribute("disabled")).toBe(true);
  });

  it("unticks consent after a failed draft", async () => {
    const transport = fakeTransport({
      generateProposedContract: vi.fn(() => Promise.reject({ code: "transport_unavailable", message: "down" } satisfies ErrorEnvelope)),
    });
    await renderDraft(transport);
    pick("Claude Code");
    fireEvent.click(screen.getByRole("checkbox", { name: CLAUDE_CONSENT }));
    typeTask();
    fireEvent.click(draftButton());

    expect(await screen.findByRole("alert")).toBeTruthy();
    expect((screen.getByRole("checkbox", { name: CLAUDE_CONSENT }) as HTMLInputElement).checked).toBe(false);
  });

  it("unticks consent when the engine changes", async () => {
    await renderDraft(fakeTransport());
    pick("Claude Code");
    fireEvent.click(screen.getByRole("checkbox", { name: CLAUDE_CONSENT }));

    pick("Codex");
    expect((screen.getByRole("checkbox", { name: CODEX_CONSENT }) as HTMLInputElement).checked).toBe(false);

    pick("Claude Code");
    expect((screen.getByRole("checkbox", { name: CLAUDE_CONSENT }) as HTMLInputElement).checked).toBe(false);
  });
});

describe("Draft with AI: request", () => {
  it("a double click sends one request, and progress is shown while drafting", async () => {
    let finish!: (value: SecurityContract) => void;
    const transport = fakeTransport({
      generateProposedContract: vi.fn(() => new Promise<SecurityContract>((resolve) => (finish = resolve))),
    });
    await renderDraft(transport);
    pick("Built-in template (no AI)");
    typeTask();

    fireEvent.click(draftButton());
    fireEvent.click(screen.getByRole("button", { name: "Drafting…" }));

    expect(transport.generateProposedContract).toHaveBeenCalledTimes(1);
    expect(screen.getByText("Drafting. This usually takes a few seconds and can take up to 90.")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Drafting…" }).hasAttribute("aria-describedby")).toBe(false);
    expect((screen.getByLabelText("Describe the task") as HTMLTextAreaElement).disabled).toBe(true);
    expect(radio("Built-in template (no AI)").disabled).toBe(true);

    await act(async () => finish(draftContract({ proposalSource: "template" })));
    expect(await screen.findByRole("heading", { level: 3, name: "Template suggestion: Drafted contract" })).toBeTruthy();
    expect((screen.getByLabelText("Describe the task") as HTMLTextAreaElement).disabled).toBe(false);
  });

  it("shows a backend error as code and message", async () => {
    const transport = fakeTransport({
      generateProposedContract: vi.fn(() => Promise.reject({ code: "local_model_unavailable", message: "Model not running." } satisfies ErrorEnvelope)),
    });
    await renderDraft(transport);
    pick("Built-in template (no AI)");
    typeTask();
    fireEvent.click(draftButton());

    expect((await screen.findByRole("alert")).textContent).toBe("Error: local_model_unavailable: Model not running.");
    expect(document.activeElement).toBe(screen.getByRole("alert"));
    expect(screen.queryByRole("heading", { level: 3 })).toBeNull();
  });

  it("clears the previous suggestion when a new request starts", async () => {
    let finish!: (value: SecurityContract) => void;
    const transport = fakeTransport({
      generateProposedContract: vi
        .fn()
        .mockResolvedValueOnce(draftContract({ proposalSource: "template" }))
        .mockImplementationOnce(() => new Promise<SecurityContract>((resolve) => (finish = resolve))),
    });
    await renderDraft(transport);
    pick("Built-in template (no AI)");
    typeTask();
    fireEvent.click(draftButton());
    await screen.findByRole("heading", { level: 3, name: "Template suggestion: Drafted contract" });

    fireEvent.click(draftButton());

    expect(screen.queryByRole("heading", { level: 3 })).toBeNull();
    await act(async () => finish(draftContract({ proposalSource: "template" })));
  });

  it("Cancel stays usable while drafting, and a late answer after unmount does nothing", async () => {
    let finish!: (value: SecurityContract) => void;
    const transport = fakeTransport({
      generateProposedContract: vi.fn(() => new Promise<SecurityContract>((resolve) => (finish = resolve))),
    });
    const { unmount, onCancel, onCreated } = await renderDraft(transport);
    pick("Built-in template (no AI)");
    typeTask();
    fireEvent.click(draftButton());

    const cancel = screen.getByRole("button", { name: "Cancel" });
    expect(cancel.hasAttribute("disabled")).toBe(false);
    fireEvent.click(cancel);
    expect(onCancel).toHaveBeenCalledTimes(1);

    unmount();
    await act(async () => finish(draftContract({ proposalSource: "template" })));
    expect(onCreated).not.toHaveBeenCalled();
    expect(transport.createContract).not.toHaveBeenCalled();
  });
});

describe("Draft with AI: suggestion", () => {
  it("labels an AI suggestion, says it is not authorized, and shows the task it came from", async () => {
    await renderDraft(fakeTransport());
    await draftWithClaude();

    const card = suggestionCard("AI suggestion: Drafted contract");
    await waitFor(() => expect(document.activeElement).toBe(card.querySelector("h3")));
    expect(within(card).getByText("Proposed — not authorized").className).toBe("status status-proposed");
    expect(within(card).getByText("Simulated", { selector: ".badge" })).toBeTruthy();
    expect(within(card).getByText("Source: Claude Code account")).toBeTruthy();
    expect(within(card).getByText("This is a suggestion. It protects nothing and allows nothing until you create the contract.")).toBeTruthy();
    expect(within(card).getByText("Drafted from this task: Read the project")).toBeTruthy();
  });

  it("labels a template suggestion, and treats a missing source as a template", async () => {
    await renderDraft(fakeTransport({ generateProposedContract: vi.fn(async () => draftContract({ proposalSource: undefined })) }));
    pick("Built-in template (no AI)");
    typeTask();
    fireEvent.click(draftButton());

    const card = await waitFor(() => suggestionCard("Template suggestion: Drafted contract"));
    expect(within(card).getByText("Source: Template")).toBeTruthy();
  });

  it("shows the rules, and the backend diff against the active contract once the blast radius is opened", async () => {
    const transport = fakeTransport();
    await renderDraft(transport);
    await draftWithClaude();

    const card = suggestionCard("AI suggestion: Drafted contract");
    expect(card.querySelector(".rule-list")?.textContent).toContain(
      "Effect: allow, action: file_read, resource: /ws/src/**, enabled",
    );
    fireEvent.click(within(card).getByRole("button", { name: "Show blast radius" }));
    expect(await within(card).findByText("Compared with Older contract (active).")).toBeTruthy();
    expect(transport.listContracts).toHaveBeenCalledWith({ agentId: "agt_one", status: "active" });
    expect(transport.calculatePermissionDiff).toHaveBeenCalledWith({
      targetContractId: "ctr_draft",
      baseContractId: "ctr_active",
    });
    expect(within(card).getByRole("heading", { level: 3, name: "Added (1)" })).toBeTruthy();
    expect(within(card).getByRole("button", { name: "Hide blast radius" })).toBeTruthy();
  });

  it("says a draft with no rules would deny everything", async () => {
    await renderDraft(fakeTransport({ generateProposedContract: vi.fn(async () => draftContract({ rules: [] })) }));
    await draftWithClaude();

    const card = suggestionCard("AI suggestion: Drafted contract");
    expect(within(card).getByText("Next: this draft has no rules, so creating it would deny everything.")).toBeTruthy();
    expect(card.querySelector(".rule-list")).toBeNull();
  });

  it("puts the next step and Create above the rule list, with the blast radius closed", async () => {
    const transport = fakeTransport();
    await renderDraft(transport);
    await draftWithClaude();

    const card = suggestionCard("AI suggestion: Drafted contract");
    const next = within(card).getByText("Next: check the 1 rule below, then create the contract to start using it.");
    const create = within(card).getByRole("button", { name: "Create contract…" });
    const rules = card.querySelector(".rule-list") as HTMLElement;
    expect(next.compareDocumentPosition(create) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(create.compareDocumentPosition(rules) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();

    expect(within(card).getByRole("button", { name: "Show blast radius" }).getAttribute("aria-expanded")).toBe("false");
    expect(transport.calculatePermissionDiff).not.toHaveBeenCalled();
  });

  it.each([
    [0, "Next: this draft has no rules, so creating it would deny everything."],
    [2, "Next: check the 2 rules below, then create the contract to start using it."],
  ])("with %i rules, the next step says: %s", async (count, text) => {
    const rule = draftContract().rules[0];
    const rules = Array.from({ length: count }, (_, i) => ({ ...rule, id: `rul_${i}` }));
    await renderDraft(fakeTransport({ generateProposedContract: vi.fn(async () => draftContract({ rules })) }));
    pick("Built-in template (no AI)");
    typeTask();
    fireEvent.click(draftButton());

    expect(await screen.findByText(text)).toBeTruthy();
  });
});

describe("Draft with AI: create", () => {
  it("does not create until the confirm dialog's Create, then creates once with the user's confirmation", async () => {
    const transport = fakeTransport();
    const { onCreated } = await renderDraft(transport);
    await draftWithClaude();

    const dialog = await openCreate();
    expect(transport.createContract).not.toHaveBeenCalled();

    fireEvent.click(within(dialog).getByRole("button", { name: "Create" }));

    await waitFor(() => expect(onCreated).toHaveBeenCalledTimes(1));
    expect(transport.createContract).toHaveBeenCalledTimes(1);
    expect(transport.createContract).toHaveBeenCalledWith(
      expect.objectContaining({ agentId: "agt_one", name: "Drafted contract", userConfirmed: true }),
    );
    expect(onCreated).toHaveBeenCalledWith(expect.objectContaining({ id: "ctr_created", name: "Drafted contract (saved)" }));
  });

  it("the create confirmation says it replaces the current contract, restarts the session and denies waiting approvals", async () => {
    await renderDraft(fakeTransport());
    await draftWithClaude();

    const dialog = await openCreate();
    expect(
      within(dialog).getByText(
        "This replaces the agent's current contract, starts a new simulated session under these rules, and denies any approvals still waiting. Check every rule first: the draft may be wrong.",
      ),
    ).toBeTruthy();
  });

  it("a failed create keeps the draft and shows the error", async () => {
    const transport = fakeTransport({
      createContract: vi.fn(() => Promise.reject({ code: "conflict", message: "agent is busy" } satisfies ErrorEnvelope)),
    });
    const { onCreated } = await renderDraft(transport);
    await draftWithClaude();

    fireEvent.click(within(await openCreate()).getByRole("button", { name: "Create" }));

    expect((await screen.findByRole("alert")).textContent).toBe("Error: conflict: agent is busy");
    expect(onCreated).not.toHaveBeenCalled();
    expect(await screen.findByRole("heading", { level: 3, name: "AI suggestion: Drafted contract" })).toBeTruthy();
  });
});

describe("Draft with AI: kept mounted while hidden", () => {
  const mounted = (transport: Transport, visible: boolean) => (
    <main>
      <DraftContract transport={transport} visible={visible} onCreated={vi.fn()} onCancel={vi.fn()} />
    </main>
  );
  const waitForChecks = async () => {
    await screen.findByRole("option", { name: "Demo agent one" });
    await waitFor(() => expect(screen.queryByText("Checking…")).toBeNull());
  };

  it("checks the engines again when shown again, and not while hidden", async () => {
    const transport = fakeTransport({
      getLocalModelStatus: vi
        .fn<Transport["getLocalModelStatus"]>()
        .mockResolvedValueOnce(localModel("disabled"))
        .mockResolvedValue(localModel("ready", "synthetic-model")),
    });
    const view = render(mounted(transport, true));
    await waitForChecks();
    expect(radio("Local model").disabled).toBe(true);

    view.rerender(mounted(transport, false));
    expect(transport.listAiAccounts).toHaveBeenCalledTimes(1);
    expect(transport.getLocalModelStatus).toHaveBeenCalledTimes(1);

    view.rerender(mounted(transport, true));
    await waitFor(() => expect(radio("Local model").disabled).toBe(false));
    expect(transport.listAiAccounts).toHaveBeenCalledTimes(2);
    expect(transport.getLocalModelStatus).toHaveBeenCalledTimes(2);
  });

  it("a draft that finishes while hidden does not take focus", async () => {
    let finish!: (value: SecurityContract) => void;
    const transport = fakeTransport({
      generateProposedContract: vi.fn(() => new Promise<SecurityContract>((resolve) => (finish = resolve))),
    });
    const view = render(mounted(transport, true));
    await waitForChecks();
    typeTask("Read the project");
    pick("Built-in template (no AI)");
    fireEvent.click(draftButton());

    view.rerender(mounted(transport, false));
    await act(async () => finish(draftContract({ proposalSource: "template", rules: [] })));

    expect(screen.getByRole("heading", { level: 3, name: "Template suggestion: Drafted contract" })).toBeTruthy();
    expect(document.activeElement).toBe(document.body);
  });

  it("a draft that finishes while shown takes focus on its heading", async () => {
    let finish!: (value: SecurityContract) => void;
    const transport = fakeTransport({
      generateProposedContract: vi.fn(() => new Promise<SecurityContract>((resolve) => (finish = resolve))),
    });
    render(mounted(transport, true));
    await waitForChecks();
    typeTask("Read the project");
    pick("Built-in template (no AI)");
    fireEvent.click(draftButton());

    await act(async () => finish(draftContract({ proposalSource: "template", rules: [] })));

    expect(document.activeElement).toBe(screen.getByRole("heading", { level: 3, name: "Template suggestion: Drafted contract" }));
  });
});

describe("Draft with AI: accessibility", () => {
  it("passes an axe check on the empty form and with a suggestion shown", async () => {
    await renderDraft(fakeTransport());
    await expectNoAxeViolations(document.body);

    await draftWithClaude();
    const card = suggestionCard("AI suggestion: Drafted contract");
    fireEvent.click(within(card).getByRole("button", { name: "Show blast radius" }));
    await within(card).findByText("Compared with Older contract (active).");
    await expectNoAxeViolations(document.body);
  });
});

describe("Draft with AI: Google Antigravity and API keys", () => {
  const ANTIGRAVITY = "Google Antigravity (not tested yet)";
  const ANTIGRAVITY_CONSENT = "Send this task description and the workspace path to Google (Google Antigravity)";
  const API_KEY = "API key: OpenAI (not tested with the live service yet)";
  const cloud = (overrides: Partial<CloudModelStatus> = {}): CloudModelStatus => ({
    provider: "openai",
    state: "ready",
    keyConfigured: true,
    consentedAt: "2026-12-20T09:00:00Z",
    authority: "advisory",
    lastCheckedAt: "2026-12-20T09:00:00Z",
    provenance: "simulated",
    ...overrides,
  });

  it("says plainly when agy is not installed", async () => {
    await renderDraft(fakeTransport({ listAiAccounts: vi.fn(async () => [account("antigravity", "not_installed")]) }));

    expect(radio(ANTIGRAVITY).disabled).toBe(true);
    expect(described(radio(ANTIGRAVITY))).toBe(
      "Not installed. Install the agy command line tool and sign in, then check again.",
    );
  });

  it("drafts with Antigravity only after consent that names Google", async () => {
    const transport = fakeTransport({
      listAiAccounts: vi.fn(async () => [account("antigravity", "ready")]),
    });
    const { container } = await renderDraft(transport);
    pick(ANTIGRAVITY);
    typeTask();
    expect(draftButton().hasAttribute("disabled")).toBe(true);
    fireEvent.click(screen.getByRole("checkbox", { name: ANTIGRAVITY_CONSENT }));
    await expectNoAxeViolations(container);
    fireEvent.click(draftButton());

    await waitFor(() =>
      expect(transport.generateProposedContract).toHaveBeenCalledWith({
        agentId: "agt_one",
        intent: "Synthetic task",
        engine: "antigravity",
        consentToSendIntent: true,
      }),
    );
  });

  it("lists an API key only when it is saved and turned on, after the signed-in tools", async () => {
    await renderDraft(
      fakeTransport({
        getCloudModelStatus: vi.fn(async () => [
          cloud(),
          cloud({ provider: "anthropic", state: "disabled", consentedAt: undefined }),
          cloud({ provider: "gemini", state: "key_missing", keyConfigured: false }),
        ]),
      }),
    );

    const names = screen.getAllByRole("radio").map((r) => (r as HTMLInputElement).value);
    expect(names).toEqual(["claude_code", "codex", "antigravity", "cloud:openai", "local_model", "template"]);
    expect(described(radio(API_KEY))).toContain("Sends the task description to OpenAI");
  });

  it("drafts with an API key as a cloud_model request", async () => {
    const transport = fakeTransport({ getCloudModelStatus: vi.fn(async () => [cloud()]) });
    const { container } = await renderDraft(transport);
    pick(API_KEY);
    typeTask();
    await expectNoAxeViolations(container);
    fireEvent.click(draftButton());

    await waitFor(() =>
      expect(transport.generateProposedContract).toHaveBeenCalledWith({
        agentId: "agt_one",
        intent: "Synthetic task",
        engine: "cloud_model",
        cloudProvider: "openai",
      }),
    );
  });

  it("does not let an unreachable provider be chosen", async () => {
    await renderDraft(fakeTransport({ getCloudModelStatus: vi.fn(async () => [cloud({ state: "unreachable" })]) }));

    expect(radio(API_KEY).disabled).toBe(true);
  });
});
