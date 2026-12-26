// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import type {
  Agent,
  CreateContractRequest,
  ErrorEnvelope,
  SecurityContract,
  Transport,
  ValidateContractRequest,
  ValidateContractResponse,
} from "@sentinel/shared-types";
import { afterEach, describe, expect, it, vi } from "vitest";
import { expectNoAxeViolations } from "../test/axe";
import { MockTransport } from "../transport/mock";
import { Contracts } from "./Contracts";

afterEach(() => {
  cleanup();
  localStorage.clear();
});

// Synthetic fixtures only. Ids use the spec prefixes; resources are absolute /ws paths.
const agents: Agent[] = [
  {
    id: "agt_one",
    kind: "claude_code",
    displayName: "Demo agent one",
    status: "configured",
    provenance: "simulated",
    createdAt: "2026-12-01T09:00:00Z",
    updatedAt: "2026-12-01T09:00:00Z",
  },
  {
    id: "agt_two",
    kind: "claude_code",
    displayName: "Demo agent two",
    status: "configured",
    provenance: "simulated",
    createdAt: "2026-12-01T09:00:00Z",
    updatedAt: "2026-12-01T09:00:00Z",
  },
];

const existing: SecurityContract = {
  id: "ctr_existing",
  agentId: "agt_one",
  name: "Newer proposal",
  status: "proposed",
  defaultEffect: "deny",
  rules: [],
  provenance: "simulated",
  createdAt: "2026-12-09T09:00:00Z",
  updatedAt: "2026-12-10T09:00:00Z",
};

const CREATE_CONSEQUENCE =
  "This replaces the agent's current contract and denies any approvals still waiting. Check every rule first.";

const validOk = async (): Promise<ValidateContractResponse> => ({ valid: true, errors: [] });

// Stateful: the list reloads after a create, so it must show what the backend now holds.
const fakeTransport = (overrides: Partial<Transport> = {}): Transport => {
  const stored: SecurityContract[] = [existing];
  return {
    listContracts: vi.fn(async () => [...stored]),
    listAgents: vi.fn(async () => agents),
    getWorkspace: vi.fn(async () => ({ workspaceRoot: "/ws/demo", provenance: "mock" as const })),
    validateContract: vi.fn(validOk),
    createContract: vi.fn(async (req: CreateContractRequest): Promise<SecurityContract> => {
      const created: SecurityContract = {
        id: "ctr_created",
        agentId: req.agentId,
        // The backend's copy of the name, not the request's, so the test shows the notice uses the response.
        name: `${req.name} (saved)`,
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
    ...overrides,
  } as unknown as Transport;
};

// Rendered inside <main> as App does, so the axe region rule sees a landmark.
const renderContracts = async (transport: Transport) => {
  render(
    <main>
      <Contracts transport={transport} />
    </main>,
  );
  await screen.findByRole("heading", { level: 2, name: "Newer proposal" });
};

/** Opens the editor and waits for the agent list, so the select has its options. */
const openEditor = async (firstAgent = "Demo agent one") => {
  fireEvent.click(screen.getByRole("button", { name: "New contract" }));
  await screen.findByRole("heading", { level: 2, name: "New contract" });
  await screen.findByRole("option", { name: firstAgent });
};

const type = (label: string, value: string) => fireEvent.change(screen.getByLabelText(label), { target: { value } });
const ruleGroup = (n: number) => screen.getByRole("group", { name: `Rule ${n}` });
const addRule = () => fireEvent.click(screen.getByRole("button", { name: "Add rule" }));

/** Fills name and the first rule's resource, so a check or create has a complete draft. */
const fillBasics = () => {
  type("Name", "Synthetic ops contract");
  addRule();
  type("Resource", "/ws/src/**");
};

/** Focuses the trigger, as a keyboard or pointer user would, then opens the dialog. */
const openDialog = async (triggerName: string) => {
  const trigger = screen.getByRole("button", { name: triggerName });
  trigger.focus();
  fireEvent.click(trigger);
  return screen.findByRole("alertdialog");
};

describe("Contract editor: opening and agents", () => {
  it("New contract opens the editor and loads agents into the select", async () => {
    await renderContracts(fakeTransport());
    await openEditor();

    const select = screen.getByLabelText("Agent") as HTMLSelectElement;
    expect(select.value).toBe("agt_one");
    expect(within(select).getByRole("option", { name: "Demo agent two" })).toBeTruthy();
  });

  it("keeps the resource as typed: no capital letters or corrections from the system", async () => {
    await renderContracts(fakeTransport());
    await openEditor();
    addRule();

    const resource = screen.getByLabelText("Resource");
    expect(resource.getAttribute("autocapitalize")).toBe("none");
    expect(resource.getAttribute("autocorrect")).toBe("off");
    expect(resource.getAttribute("spellcheck")).toBe("false");
  });

  it("Cancel returns to the list and moves focus back to New contract", async () => {
    await renderContracts(fakeTransport());
    await openEditor();

    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));

    expect(await screen.findByRole("heading", { level: 2, name: "Newer proposal" })).toBeTruthy();
    await waitFor(() =>
      expect(document.activeElement).toBe(screen.getByRole("button", { name: "New contract" })),
    );
  });

  it("says when no agents are registered and disables Create", async () => {
    await renderContracts(fakeTransport({ listAgents: vi.fn(async () => []) }));
    fireEvent.click(screen.getByRole("button", { name: "New contract" }));
    await screen.findByText("No agents registered.");

    expect(screen.getByRole("button", { name: "Create contract…" }).hasAttribute("disabled")).toBe(true);
  });

  it("shows an agent load failure in an alert and keeps Create disabled", async () => {
    const error: ErrorEnvelope = { code: "transport_unavailable", message: "The backend is down." };
    await renderContracts(fakeTransport({ listAgents: vi.fn(() => Promise.reject(error)) }));
    fireEvent.click(screen.getByRole("button", { name: "New contract" }));

    expect((await screen.findByRole("alert")).textContent).toBe("Error: transport_unavailable: The backend is down.");
    expect(screen.getByRole("button", { name: "Create contract…" }).hasAttribute("disabled")).toBe(true);
  });
});

describe("Contract editor: rules", () => {
  it("a new rule defaults to deny and gets focus, and Remove rule removes it", async () => {
    await renderContracts(fakeTransport());
    await openEditor();

    addRule();
    const first = ruleGroup(1);
    expect((within(first).getByLabelText("Effect") as HTMLSelectElement).value).toBe("deny");
    await waitFor(() => expect(document.activeElement).toBe(within(first).getByLabelText("Effect")));

    addRule();
    fireEvent.click(within(ruleGroup(1)).getByRole("button", { name: "Remove rule 1" }));

    expect(screen.getAllByRole("group", { name: /^Rule/ })).toHaveLength(1);
    expect(screen.getByRole("group", { name: "Rule 1" })).toBeTruthy();
  });
});

describe("Contract editor: check with backend", () => {
  it("sends the draft as a request without internal rule keys", async () => {
    const transport = fakeTransport();
    await renderContracts(transport);
    await openEditor();
    fillBasics();

    fireEvent.click(screen.getByRole("button", { name: "Check with backend" }));

    await waitFor(() =>
      expect(transport.validateContract).toHaveBeenCalledWith({
        agentId: "agt_one",
        name: "Synthetic ops contract",
        rules: [{ effect: "deny", actionKind: "file_read", resource: "/ws/src/**", enabled: true }],
      } satisfies ValidateContractRequest),
    );
    expect(await screen.findByText("The backend found no problems.")).toBeTruthy();
  });

  it("places backend errors next to Name and inside the right rule, and links them with aria", async () => {
    const transport = fakeTransport({
      validateContract: vi.fn(async (): Promise<ValidateContractResponse> => ({
        valid: false,
        errors: [
          { path: "name", code: "invalid_argument", message: "Name is too long" },
          { path: "rules[1].resource", code: "invalid_argument", message: "Resource must be absolute" },
          { path: "rules[7].effect", code: "invalid_argument", message: "Unknown rule" },
        ],
      })),
    });
    await renderContracts(transport);
    await openEditor();
    fillBasics();
    addRule();
    fireEvent.click(screen.getByRole("button", { name: "Check with backend" }));

    const name = await screen.findByLabelText("Name");
    expect(name.getAttribute("aria-invalid")).toBe("true");
    expect(document.getElementById(name.getAttribute("aria-describedby") ?? "")?.textContent).toBe(
      "Error: Name is too long",
    );

    const second = ruleGroup(2);
    const resource = within(second).getByLabelText("Resource");
    expect(resource.getAttribute("aria-invalid")).toBe("true");
    expect(document.getElementById(resource.getAttribute("aria-describedby") ?? "")?.textContent).toBe(
      "Error: Resource must be absolute",
    );
    expect(within(ruleGroup(1)).getByLabelText("Resource").getAttribute("aria-invalid")).toBeNull();

    // A path that names no rule the draft has is shown at the top of the form, not dropped.
    expect(within(screen.getByRole("alert")).getByText("Error: Unknown rule")).toBeTruthy();
    expect(screen.queryByText("The backend found no problems.")).toBeNull();
  });

  it("shows a transport rejection and never reads as no problems", async () => {
    const transport = fakeTransport({
      validateContract: vi.fn(() => Promise.reject({ code: "internal", message: "backend crashed" } satisfies ErrorEnvelope)),
    });
    await renderContracts(transport);
    await openEditor();
    fillBasics();

    fireEvent.click(screen.getByRole("button", { name: "Check with backend" }));

    expect(await screen.findByText("Error: internal: backend crashed")).toBeTruthy();
    expect(screen.queryByText("The backend found no problems.")).toBeNull();
  });

  it("drops a check answer when the draft was edited while it was running", async () => {
    let answer: (value: ValidateContractResponse) => void = () => {};
    const transport = fakeTransport({
      validateContract: vi.fn(() => new Promise<ValidateContractResponse>((resolve) => (answer = resolve))),
    });
    await renderContracts(transport);
    await openEditor();
    fillBasics();

    fireEvent.click(screen.getByRole("button", { name: "Check with backend" }));
    type("Resource", "/ws/other/**");
    answer({ valid: true, errors: [] });

    await waitFor(() => expect(screen.getByRole("button", { name: "Check with backend" })).toHaveProperty("disabled", false));
    expect(screen.queryByText("The backend found no problems.")).toBeNull();
  });
});

describe("Contract editor: create", () => {
  it("asks for confirmation with the consequence, and Cancel does not create", async () => {
    const transport = fakeTransport();
    await renderContracts(transport);
    await openEditor();
    fillBasics();

    const dialog = await openDialog("Create contract…");
    expect(within(dialog).getByRole("heading", { name: "Create and activate this contract?" })).toBeTruthy();
    expect(within(dialog).getByText(CREATE_CONSEQUENCE)).toBeTruthy();

    fireEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));

    await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
    expect(transport.createContract).not.toHaveBeenCalled();
    expect(screen.getByRole("heading", { level: 2, name: "New contract" })).toBeTruthy();
  });

  it("creates once with userConfirmed true, closes the editor and puts the backend copy at the top", async () => {
    const transport = fakeTransport();
    await renderContracts(transport);
    await openEditor();
    fillBasics();

    const dialog = await openDialog("Create contract…");
    fireEvent.click(within(dialog).getByRole("button", { name: "Create" }));

    expect(await screen.findByText("Created Synthetic ops contract (saved). Status: active.")).toBeTruthy();
    await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
    expect(transport.createContract).toHaveBeenCalledTimes(1);
    expect(transport.createContract).toHaveBeenCalledWith(
      expect.objectContaining({ agentId: "agt_one", name: "Synthetic ops contract", userConfirmed: true }),
    );
    expect(screen.queryByRole("heading", { level: 2, name: "New contract" })).toBeNull();
    // The list reloads from the backend after the create, so wait for it.
    await waitFor(() =>
      expect(screen.getAllByRole("heading", { level: 2 }).map((h) => h.textContent)).toEqual([
        "Synthetic ops contract (saved)",
        "Newer proposal",
      ]),
    );
  });

  it("shows no success text until createContract resolves", async () => {
    let resolveCreate: (value: SecurityContract) => void = () => {};
    const transport = fakeTransport({
      createContract: vi.fn(() => new Promise<SecurityContract>((resolve) => (resolveCreate = resolve))),
    });
    await renderContracts(transport);
    await openEditor();
    fillBasics();

    const dialog = await openDialog("Create contract…");
    fireEvent.click(within(dialog).getByRole("button", { name: "Create" }));

    expect(await within(dialog).findByRole("button", { name: "Creating…" })).toHaveProperty("disabled", true);
    expect(screen.queryByText(/^Created /)).toBeNull();

    resolveCreate({
      id: "ctr_created",
      agentId: "agt_one",
      name: "Synthetic ops contract",
      status: "active",
      defaultEffect: "deny",
      rules: [],
      provenance: "mock",
      createdAt: "2026-12-20T10:00:00Z",
      updatedAt: "2026-12-20T10:00:00Z",
    });
    expect(await screen.findByText("Created Synthetic ops contract. Status: active.")).toBeTruthy();
  });

  it("a contract_invalid failure keeps the draft, shows the alert and places field errors from the submit result", async () => {
    const nameError = { path: "name", code: "invalid_argument" as const, message: "Name is required" };
    const transport = fakeTransport({
      validateContract: vi.fn(async () => ({ valid: false, errors: [nameError] })),
    });
    await renderContracts(transport);
    await openEditor();
    fillBasics();

    const dialog = await openDialog("Create contract…");
    fireEvent.click(within(dialog).getByRole("button", { name: "Create" }));

    expect((await screen.findByRole("alert")).textContent).toBe(
      "Error: contract_invalid: The contract failed validation.",
    );
    expect(transport.createContract).not.toHaveBeenCalled();
    expect((screen.getByLabelText("Name") as HTMLInputElement).value).toBe("Synthetic ops contract");
    expect((screen.getByLabelText("Resource") as HTMLInputElement).value).toBe("/ws/src/**");
    await waitFor(() =>
      expect(screen.getByLabelText("Name").getAttribute("aria-invalid")).toBe("true"),
    );
    expect(screen.getByText("Error: Name is required")).toBeTruthy();
    // Field errors are not announced by themselves, so the status line says that there are some.
    expect(screen.getByText("The check did not pass. See the errors above.").tagName).toBe("OUTPUT");
    // The errors come from submitDraft's own validation, with no second check.
    expect(transport.validateContract).toHaveBeenCalledTimes(1);
  });

  it("another failure code shows the alert and keeps the draft", async () => {
    const transport = fakeTransport({
      createContract: vi.fn(() => Promise.reject({ code: "not_found", message: "agent not found" } satisfies ErrorEnvelope)),
    });
    await renderContracts(transport);
    await openEditor();
    fillBasics();

    const dialog = await openDialog("Create contract…");
    fireEvent.click(within(dialog).getByRole("button", { name: "Create" }));

    expect((await screen.findByRole("alert")).textContent).toBe("Error: not_found: agent not found");
    expect(screen.getByRole("heading", { level: 2, name: "New contract" })).toBeTruthy();
    expect((screen.getByLabelText("Name") as HTMLInputElement).value).toBe("Synthetic ops contract");
  });

  it("creates a contract end to end through MockTransport", async () => {
    render(
      <main>
        <Contracts transport={new MockTransport()} />
      </main>,
    );
    await waitFor(() => expect(screen.queryByText("Loading contracts…")).toBeNull());
    await openEditor("Claude Code (unconfigured demo)");
    fillBasics();

    const dialog = await openDialog("Create contract…");
    fireEvent.click(within(dialog).getByRole("button", { name: "Create" }));

    expect(await screen.findByText("Created Synthetic ops contract. Status: active.")).toBeTruthy();
    // The list reloads from the backend. Contracts saved in the same second tie on updatedAt, so only presence is checked.
    await waitFor(() => expect(screen.getByRole("heading", { level: 2, name: "Synthetic ops contract" })).toBeTruthy());
  });

  it("passes an axe check with rules and errors shown, and with the confirm dialog open", async () => {
    const transport = fakeTransport({
      validateContract: vi.fn(async (): Promise<ValidateContractResponse> => ({
        valid: false,
        errors: [
          { path: "name", code: "invalid_argument", message: "Name is required" },
          { path: "rules[0].resource", code: "invalid_argument", message: "Resource must be absolute" },
        ],
      })),
    });
    await renderContracts(transport);
    await openEditor();
    fillBasics();
    fireEvent.click(screen.getByRole("button", { name: "Check with backend" }));
    await screen.findByText("Error: Name is required");
    await expectNoAxeViolations(document.body);

    await openDialog("Create contract…");
    await expectNoAxeViolations(document.body);
  });
});

describe("Contract editor: safety profiles", () => {
  const level = (name: string) => screen.getByRole("radio", { name }) as HTMLInputElement;
  const pickerReady = () => screen.findByText(/^Pick a level/);
  const ownList = () => screen.getByLabelText("My profiles") as HTMLSelectElement;

  it("starts with no level chosen and no rules", async () => {
    await renderContracts(fakeTransport());
    await openEditor();
    await pickerReady();
    expect(screen.getAllByRole("radio").filter((r) => (r as HTMLInputElement).checked)).toEqual([]);
    expect(screen.queryByRole("group", { name: /^Rule/ })).toBeNull();
  });

  it("a level fills in the rules for the folder, and only Create sends them", async () => {
    const transport = fakeTransport();
    await renderContracts(transport);
    await openEditor();
    await pickerReady();
    fireEvent.click(level("Lockdown"));

    expect(level("Lockdown").checked).toBe(true);
    expect((screen.getByLabelText("Name") as HTMLInputElement).value).toBe("Lockdown");
    expect(screen.getByText("/ws/demo/**")).toBeTruthy();
    expect(screen.getByText(/^Lockdown filled in 10 rules for \/ws\/demo\./)).toBeTruthy();
    expect(transport.createContract).not.toHaveBeenCalled();
    await expectNoAxeViolations(document.body);

    fireEvent.click(screen.getByRole("button", { name: "Create contract…" }));
    fireEvent.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Create" }));
    await waitFor(() => expect(transport.createContract).toHaveBeenCalledTimes(1));
    const [request] = vi.mocked(transport.createContract).mock.calls[0]!;
    expect(request.userConfirmed).toBe(true);
    expect(request.rules.filter((r) => r.effect === "allow").map((r) => r.resource)).toEqual(["/ws/demo/**"]);
  });

  it("dragging across the stops picks each one, and moving without the button held does not", async () => {
    await renderContracts(fakeTransport());
    await openEditor();
    await pickerReady();
    const stop = level("Strict").closest("label")!;
    fireEvent.pointerEnter(stop, { buttons: 0 });
    expect(level("Strict").checked).toBe(false);
    fireEvent.pointerEnter(stop, { buttons: 1 });
    expect(level("Strict").checked).toBe(true);
  });

  it("changing a rule unselects the level, and a level never loses the user's own rules", async () => {
    await renderContracts(fakeTransport());
    await openEditor();
    await pickerReady();
    fireEvent.click(level("Tense"));
    fireEvent.click(screen.getByRole("button", { name: "Change these rules" }));
    fireEvent.change(within(ruleGroup(1)).getByLabelText("Resource"), { target: { value: "/ws/demo/src/**" } });
    expect(level("Tense").checked).toBe(false);
    expect(screen.getByText("These are your own rules now, not a profile.")).toBeTruthy();

    fireEvent.click(level("Loose"));
    fireEvent.click(level("Lockdown"));
    fireEvent.click(screen.getByRole("button", { name: "Put my rules back" }));
    expect((within(ruleGroup(1)).getByLabelText("Resource") as HTMLInputElement).value).toBe("/ws/demo/src/**");
    expect(level("Lockdown").checked).toBe(false);
    expect(screen.queryByRole("button", { name: "Put my rules back" })).toBeNull();
  });

  it("saves the rules as a profile, picks it from the list, and deletes it", async () => {
    await renderContracts(fakeTransport());
    await openEditor();
    await pickerReady();
    expect(ownList().disabled).toBe(true);
    addRule();
    fireEvent.change(within(ruleGroup(1)).getByLabelText("Resource"), { target: { value: "/ws/demo/keys/**" } });
    const name = screen.getByLabelText("Save these rules as a profile");
    fireEvent.click(screen.getByRole("button", { name: "Save profile" }));
    expect(screen.getByRole("alert").textContent).toBe("Error: Give the profile a name.");
    fireEvent.change(name, { target: { value: "My own" } });
    fireEvent.click(screen.getByRole("button", { name: "Save profile" }));
    expect(screen.getByText("Saved My own on this computer.")).toBeTruthy();
    expect(ownList().value).toBe("My own");

    fireEvent.click(level("Tense"));
    expect(ownList().value).toBe("");
    fireEvent.change(ownList(), { target: { value: "My own" } });
    expect(screen.getByText("/ws/demo/keys/**")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "Delete profile…" }));
    fireEvent.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Delete" }));
    const result = await screen.findByText("Deleted My own. Its rules are still in the form.");
    await waitFor(() => expect(document.activeElement).toBe(result));
    expect(ownList().disabled).toBe(true);
    expect(ruleGroup(1)).toBeTruthy();
  });

  it("opens the forms when the backend refuses a rule of an untouched profile", async () => {
    const transport = fakeTransport({
      validateContract: vi.fn(async () => ({
        valid: false,
        errors: [{ path: "rules[0].resource", code: "contract_invalid" as const, message: "Not a folder" }],
      })),
    });
    await renderContracts(transport);
    await openEditor();
    await pickerReady();
    fireEvent.click(level("Lockdown"));
    fireEvent.click(screen.getByRole("button", { name: "Check with backend" }));
    expect(await screen.findByText("Error: Not a folder")).toBeTruthy();
  });

  it("switches profiles off without a folder, or when the folder can't be read", async () => {
    await renderContracts(fakeTransport({ getWorkspace: vi.fn(async () => ({ provenance: "mock" as const })) }));
    await openEditor();
    expect(await screen.findByText(/^Choose the folder Claude works in on Sessions first/)).toBeTruthy();
    expect(level("Loose").matches(":disabled")).toBe(true);
    cleanup();
    await renderContracts(
      fakeTransport({ getWorkspace: vi.fn(async () => Promise.reject({ code: "internal", message: "no folder" })) }),
    );
    await openEditor();
    expect(await screen.findByText(/^Profiles need the folder Claude works in\. .*no folder/)).toBeTruthy();
    expect(level("Loose").matches(":disabled")).toBe(true);
  });
});
