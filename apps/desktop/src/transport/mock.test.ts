import { afterEach, describe, expect, it, vi } from "vitest";
import type { EventEnvelope, PermissionGraph, PolicyRuleInput, Transport } from "@sentinel/shared-types";
import { MOCK_TRANSPORT_MARKER } from "./marker.mjs";
import { INVALID_CONTRACT_NAME, MockTransport } from "./mock";

const METHODS: Record<keyof Transport, true> = {
  getAppStatus: true,
  registerAgent: true,
  listAgents: true,
  createContract: true,
  validateContract: true,
  listContracts: true,
  generateProposedContract: true,
  calculatePermissionDiff: true,
  getWorkspace: true,
  setWorkspace: true,
  listSessions: true,
  startSession: true,
  stopSession: true,
  listApprovals: true,
  resolveApproval: true,
  revokePermissions: true,
  getAuditHistory: true,
  exportEvidenceReport: true,
  configureLocalModel: true,
  getLocalModelStatus: true,
  configureCloudModel: true,
  getCloudModelStatus: true,
  clearCloudKey: true,
  listAiAccounts: true,
  runSafetyDrill: true,
  tightenContract: true,
  getOutsideContentLock: true,
  clearOutsideContentLock: true,
  getRuleUsage: true,
  subscribeEvents: true,
};

// Synthetic IDs taken from tests/fixtures.
const AGENT = "agt_01J9Z3K8V0XQ7T5R2M4NAGT002";
const ACTIVE_CONTRACT = "ctr_01J9Z3K8V0XQ7T5R2M4NCTR002";
const ACTIVE_SESSION = "ses_01J9Z3K8V0XQ7T5R2M4NSES003";
const PENDING_APPROVAL = "apr_01J9Z3K8V0XQ7T5R2M4NAPR001";
const DENIED_APPROVAL = "apr_01J9Z3K8V0XQ7T5R2M4NAPR002";
const RULE = "rul_01J9Z3K8V0XQ7T5R2M4NRBX002";

const GOOD_RULE = { effect: "allow", actionKind: "file_read", resource: "/ws/docs/**", enabled: true } as const;

/** Fails if any object with a provenance key is not labelled mock or simulated. */
function expectLabelled(value: unknown): void {
  if (Array.isArray(value)) {
    value.forEach(expectLabelled);
    return;
  }
  if (typeof value !== "object" || value === null) return;
  if ("provenance" in value) expect(["mock", "simulated"]).toContain(value.provenance);
  Object.values(value).forEach(expectLabelled);
}

const expectCode = (promise: Promise<unknown>, code: string): Promise<unknown> =>
  expect(promise).rejects.toMatchObject({ code });

describe("MockTransport", () => {
  afterEach(() => {
    vi.useRealTimers();
  });

  it("never reports an AI account as ready", async () => {
    const accounts = await new MockTransport().listAiAccounts();
    expect(accounts.map((a) => [a.provider, a.state, a.provenance])).toEqual([
      ["claude_code", "signed_out", "mock"],
      ["codex", "signed_out", "mock"],
      ["antigravity", "signed_out", "mock"],
    ]);
  });

  it("replays the drill, and tightening only adds deny rules and closes the named gap", async () => {
    const mock = new MockTransport();
    const before = await mock.runSafetyDrill();
    expectLabelled(before);
    const gap = before.results.find((r) => r.effect === "allow");
    const { contract, addedRuleIds } = await mock.tightenContract({
      contractId: before.contractId,
      attackIds: [gap!.attackId],
    });
    const added = contract.rules.filter((rule) => addedRuleIds.includes(rule.id));
    expect(added.map((rule) => rule.effect)).toEqual(["deny"]);
    const after = await mock.runSafetyDrill();
    expect(after.results.some((r) => r.effect === "allow")).toBe(false);
    await expectCode(mock.tightenContract({ contractId: before.contractId, attackIds: ["nope"] }), "not_found");
    await expectCode(mock.tightenContract({ contractId: before.contractId, attackIds: [] }), "invalid_argument");
  });

  it("clears the outside-content lock only when the user confirms", async () => {
    const mock = new MockTransport();
    expect((await mock.getOutsideContentLock()).locked).toBe(true);
    await expectCode(mock.clearOutsideContentLock({ userConfirmed: false }), "approval_required");
    expect((await mock.clearOutsideContentLock({ userConfirmed: true })).locked).toBe(false);
    expect((await mock.getOutsideContentLock()).locked).toBe(false);
  });

  it("implements every Transport method and exposes the release-check marker", () => {
    const transport = new MockTransport();
    for (const name of Object.keys(METHODS)) {
      expect(typeof transport[name as keyof Transport]).toBe("function");
    }
    expect(transport.marker).toBe(MOCK_TRANSPORT_MARKER);
  });

  it("getAppStatus returns the mock status with the local model", async () => {
    const status = await new MockTransport().getAppStatus();
    expect(status).toMatchObject({
      provenance: "mock",
      platform: "windows_wsl2",
      localModel: { state: "disabled", authority: "advisory" },
    });
  });

  it("registerAgent creates an unconfigured agent with a ULID-shaped id", async () => {
    const transport = new MockTransport();
    const agent = await transport.registerAgent({ kind: "claude_code", displayName: "Demo" });
    expect(agent).toMatchObject({ kind: "claude_code", status: "unconfigured", provenance: "mock" });
    expect(agent.id).toMatch(/^agt_[0-9ABCDEFGHJKMNPQRSTVWXYZ]{26}$/);
    expect(agent.createdAt).toMatch(/^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}Z$/);
    expect((await transport.listAgents()).map((a) => a.id)).toContain(agent.id);
  });

  it("createContract requires explicit user confirmation", async () => {
    const request = { agentId: AGENT, name: "c", rules: [GOOD_RULE], userConfirmed: false };
    await expectCode(new MockTransport().createContract(request), "approval_required");
  });

  it("createContract with confirmation returns an active contract with fresh rule ids", async () => {
    const contract = await new MockTransport().createContract({
      agentId: AGENT,
      name: "c",
      rules: [GOOD_RULE],
      userConfirmed: true,
    });
    expect(contract).toMatchObject({ status: "active", defaultEffect: "deny", provenance: "mock" });
    expect(contract.id).toMatch(/^ctr_/);
    expect(contract.rules[0]).toMatchObject({ contractId: contract.id, effect: "allow", enabled: true });
    expect(contract.rules[0].id).toMatch(/^rul_/);
  });

  it("createContract returns not_found for an unknown agent", async () => {
    await expectCode(
      new MockTransport().createContract({ agentId: "agt_missing", name: "c", rules: [], userConfirmed: true }),
      "not_found",
    );
  });

  it("createContract supersedes the agent's previous active contract and no other", async () => {
    const transport = new MockTransport();
    const created = await transport.createContract({ agentId: AGENT, name: "c", rules: [GOOD_RULE], userConfirmed: true });
    expect((await transport.listContracts({ agentId: AGENT, status: "active" })).map((c) => c.id)).toEqual([created.id]);
    const previous = (await transport.listContracts({ status: "superseded" })).find((c) => c.id === ACTIVE_CONTRACT);
    expect(previous).toMatchObject({ status: "superseded", provenance: "mock" });
  });

  it("validateContract is valid except for the one documented trigger name", async () => {
    const transport = new MockTransport();
    expect(await transport.validateContract({ agentId: AGENT, name: "c", rules: [GOOD_RULE] })).toEqual({
      valid: true,
      errors: [],
    });
    const canned = await transport.validateContract({ agentId: AGENT, name: INVALID_CONTRACT_NAME, rules: [] });
    expect(canned.valid).toBe(false);
    expect(canned.errors).toHaveLength(1);
  });

  it("listContracts filters by agent and status and returns the newest updatedAt first", async () => {
    const transport = new MockTransport();
    const all = await transport.listContracts({});
    expect(all.length).toBeGreaterThan(1);
    expect(all.every((c) => c.provenance === "mock")).toBe(true);
    const times = all.map((c) => c.updatedAt);
    expect(times).toEqual([...times].sort().reverse());
    const mine = await transport.listContracts({ agentId: AGENT });
    expect(mine.length).toBeGreaterThan(0);
    expect(mine.every((c) => c.agentId === AGENT)).toBe(true);
    const active = await transport.listContracts({ status: "active" });
    expect(active.every((c) => c.status === "active")).toBe(true);
    expect(await transport.listContracts({ agentId: "agt_missing" })).toEqual([]);
  });

  it("generateProposedContract returns a proposal that is never active", async () => {
    const transport = new MockTransport();
    const proposal = await transport.generateProposedContract({ agentId: AGENT, intent: "read docs" });
    expect(proposal).toMatchObject({ status: "proposed", rules: [], intent: "read docs", provenance: "mock" });
    await expectCode(
      transport.startSession({ agentId: AGENT, contractId: proposal.id, workspaceRoot: "/ws" }),
      "contract_invalid",
    );
    await expectCode(transport.generateProposedContract({ agentId: "agt_missing", intent: "x" }), "not_found");
  });

  it("listContracts never returns a generated proposal, but the permission diff still finds it", async () => {
    const transport = new MockTransport();
    const proposal = await transport.generateProposedContract({ agentId: AGENT, intent: "read docs" });
    expect((await transport.listContracts({})).map((c) => c.id)).not.toContain(proposal.id);
    expect((await transport.listContracts({ agentId: AGENT, status: "proposed" })).map((c) => c.id)).not.toContain(
      proposal.id,
    );
    await expect(transport.calculatePermissionDiff({ targetContractId: proposal.id })).resolves.toMatchObject({
      contractId: proposal.id,
    });
  });

  it("calculatePermissionDiff returns a labelled graph and checks both contract ids", async () => {
    const transport = new MockTransport();
    const graph = await transport.calculatePermissionDiff({ targetContractId: ACTIVE_CONTRACT });
    expect(graph).toMatchObject({ provenance: "mock" });
    expect(graph.nodes.length).toBeGreaterThan(0);
    await expectCode(transport.calculatePermissionDiff({ targetContractId: "ctr_missing" }), "not_found");
  });

  it("startSession starts an advisory session only for an active contract, and refuses while one runs", async () => {
    vi.useFakeTimers();
    const transport = new MockTransport();
    const proposal = await transport.generateProposedContract({ agentId: AGENT, intent: "read the project" });
    await expectCode(
      transport.startSession({ agentId: AGENT, contractId: proposal.id, workspaceRoot: "/ws/demo-project" }),
      "contract_invalid",
    );
    // The demo starts with a running session, so a start is refused until that one has stopped.
    await expectCode(
      transport.startSession({ agentId: AGENT, contractId: ACTIVE_CONTRACT, workspaceRoot: "/ws/demo-project" }),
      "conflict",
    );
    await transport.stopSession({ sessionId: ACTIVE_SESSION });
    await vi.runAllTimersAsync();
    const session = await transport.startSession({
      agentId: AGENT,
      contractId: ACTIVE_CONTRACT,
      workspaceRoot: "/ws/demo-project",
    });
    expect(session).toMatchObject({ state: "starting", enforcementLevel: "advisory", provenance: "mock" });
    expect(session.id).toMatch(/^ses_/);
  });

  it("stopSession moves an active session to stopping, then refuses a second stop", async () => {
    const transport = new MockTransport();
    expect(await transport.stopSession({ sessionId: ACTIVE_SESSION })).toMatchObject({ state: "stopping" });
    await expectCode(transport.stopSession({ sessionId: ACTIVE_SESSION }), "session_state_invalid");
    await expectCode(transport.stopSession({ sessionId: "ses_missing" }), "not_found");
  });

  it("demo clock: with real timers a pending approval exists and is not expired", async () => {
    const transport = new MockTransport();
    const pending = await transport.listApprovals({ status: "pending" });
    expect(pending).toHaveLength(1);
    expect(Date.parse(pending[0].expiresAt)).toBeGreaterThan(Date.now());
    expect(Date.parse(pending[0].expiresAt) - Date.parse(pending[0].requestedAt)).toBe(2 * 60_000);
  });

  it("listApprovals filters by status and session", async () => {
    // Approvals expire on wall-clock time, so pin the clock inside their window.
    vi.useFakeTimers({ toFake: ["Date"] });
    vi.setSystemTime(new Date("2026-12-20T10:08:00Z"));
    const transport = new MockTransport();
    const pending = await transport.listApprovals({ status: "pending", sessionId: ACTIVE_SESSION });
    expect(pending.length).toBeGreaterThan(0);
    expect(pending.every((a) => a.status === "pending" && a.sessionId === ACTIVE_SESSION)).toBe(true);
  });

  it("resolveApproval approves a pending request once, then reports conflict", async () => {
    vi.useFakeTimers({ toFake: ["Date"] });
    vi.setSystemTime(new Date("2026-12-20T10:08:00Z"));
    const transport = new MockTransport();
    const resolved = await transport.resolveApproval({ approvalId: PENDING_APPROVAL, resolution: "approve" });
    expect(resolved).toMatchObject({ status: "approved", resolvedAt: "2026-12-20T10:08:00Z" });
    await expectCode(transport.resolveApproval({ approvalId: PENDING_APPROVAL, resolution: "deny" }), "conflict");
    await expectCode(transport.resolveApproval({ approvalId: DENIED_APPROVAL, resolution: "approve" }), "conflict");
  });

  it("resolveApproval reports approval_expired after the window closes", async () => {
    vi.useFakeTimers({ toFake: ["Date"] });
    vi.setSystemTime(new Date("2026-12-20T10:08:00Z"));
    const transport = new MockTransport();
    vi.setSystemTime(new Date("2026-12-20T10:19:00Z"));
    await expectCode(transport.resolveApproval({ approvalId: PENDING_APPROVAL, resolution: "approve" }), "approval_expired");
    const expired = await transport.listApprovals({ status: "expired" });
    expect(expired.map((a) => a.id)).toContain(PENDING_APPROVAL);
  });

  it("revokePermissions revokes only the named rules and keeps the contract and sessions", async () => {
    const transport = new MockTransport();
    const result = await transport.revokePermissions({ contractId: ACTIVE_CONTRACT, ruleIds: [RULE] });
    expect(result.revokedRuleIds).toEqual([RULE]);
    expect(result.contract.status).toBe("active");
    expect(result.contract.rules.find((r) => r.id === RULE)?.enabled).toBe(false);
    expect(await transport.stopSession({ sessionId: ACTIVE_SESSION })).toMatchObject({ state: "stopping" });
  });

  it("revokePermissions rejects deny and require_approval rules and changes nothing", async () => {
    const DENY = "rul_01J9Z3K8V0XQ7T5R2M4NRBX003";
    const APPROVAL = "rul_01J9Z3K8V0XQ7T5R2M4NRBX004";
    const transport = new MockTransport();
    const enabledRules = async () =>
      (await transport.listContracts({})).find((c) => c.id === ACTIVE_CONTRACT)?.rules.filter((r) => r.enabled).map((r) => r.id);
    const before = await enabledRules();

    await expect(transport.revokePermissions({ contractId: ACTIVE_CONTRACT, ruleIds: [DENY] })).rejects.toMatchObject({
      code: "invalid_argument",
      message: `only allow rules can be revoked; rule ${DENY} is deny`,
    });
    await expectCode(transport.revokePermissions({ contractId: ACTIVE_CONTRACT, ruleIds: [APPROVAL] }), "invalid_argument");
    await expectCode(transport.revokePermissions({ contractId: ACTIVE_CONTRACT, ruleIds: [RULE, DENY] }), "invalid_argument");
    await expectCode(transport.revokePermissions({ contractId: ACTIVE_CONTRACT, ruleIds: [] }), "invalid_argument");
    expect(await enabledRules()).toEqual(before);
  });

  it("revokePermissions without ruleIds revokes the contract and stops its live sessions", async () => {
    const transport = new MockTransport();
    const result = await transport.revokePermissions({ contractId: ACTIVE_CONTRACT });
    expect(result.contract.status).toBe("revoked");
    await expectCode(transport.stopSession({ sessionId: ACTIVE_SESSION }), "session_state_invalid");
    await expectCode(transport.revokePermissions({ contractId: ACTIVE_CONTRACT }), "conflict");
    await expectCode(
      transport.startSession({ agentId: AGENT, contractId: ACTIVE_CONTRACT, workspaceRoot: "/ws" }),
      "contract_invalid",
    );
  });

  it("getAuditHistory pages through every event and enforces the limit", async () => {
    const transport = new MockTransport();
    const all = (await transport.getAuditHistory({ limit: 200 })).items;
    const seen: string[] = [];
    let cursor: string | undefined;
    do {
      const page = await transport.getAuditHistory({ limit: 3, cursor });
      expect(page.items.length).toBeLessThanOrEqual(3);
      seen.push(...page.items.map((e) => e.id));
      cursor = page.nextCursor ?? undefined;
    } while (cursor !== undefined);
    expect(seen).toEqual(all.map((e) => e.id));
  });

  it("decision events carry their PolicyDecision in details.decision", async () => {
    const { items } = await new MockTransport().getAuditHistory({ limit: 200 });
    const decisions = items.filter((e) => e.category === "decision");
    expect(decisions.length).toBeGreaterThan(0);
    for (const event of decisions) {
      expect(event.details?.decision).toMatchObject({ id: event.decisionId, provenance: "mock" });
    }
  });

  it("exportEvidenceReport echoes the requested format and checks session ids", async () => {
    const transport = new MockTransport();
    const report = await transport.exportEvidenceReport({ format: "markdown" });
    expect(report).toMatchObject({ format: "markdown", redacted: true, provenance: "mock" });
    await expectCode(transport.exportEvidenceReport({ sessionIds: ["ses_missing"], format: "json" }), "not_found");
  });

  it("cloud settings never return the key and never report ready", async () => {
    const transport = new MockTransport();
    const key = "dummy-key-not-real-0000";
    const s = await transport.configureCloudModel({ provider: "anthropic", enabled: true, apiKey: key, consentToSendIntent: true });
    expect(s).toMatchObject({ state: "unreachable", keyConfigured: true, authority: "advisory", provenance: "mock" });
    expect(s.consentedAt).toBeDefined();
    expect(JSON.stringify(await transport.getCloudModelStatus())).not.toContain(key);
    const noConsent = await transport.configureCloudModel({ provider: "anthropic", enabled: true, consentToSendIntent: false });
    expect(noConsent.state).toBe("disabled");
    expect(noConsent.consentedAt).toBeUndefined();
    expect((await transport.configureCloudModel({ provider: "openai", enabled: true, consentToSendIntent: true })).state).toBe("key_missing");
    expect(await transport.clearCloudKey({ provider: "anthropic" })).toMatchObject({ state: "disabled", keyConfigured: false });
  });

  it("configureLocalModel never reports ready when enabled", async () => {
    const transport = new MockTransport();
    const enabled = await transport.configureLocalModel({ enabled: true, modelName: "demo-model:mock" });
    expect(enabled).toMatchObject({ state: "unreachable", modelName: "demo-model:mock", authority: "advisory" });
    expect(await transport.getLocalModelStatus()).toMatchObject({ state: "unreachable" });
    expect(await transport.configureLocalModel({ enabled: false })).toMatchObject({ state: "disabled" });
  });

  it("every result carries mock or simulated provenance, recursively", async () => {
    const transport = new MockTransport();
    const results = await Promise.all([
      transport.getAppStatus(),
      transport.listAgents(),
      transport.listApprovals({}),
      transport.getAuditHistory({}),
      transport.exportEvidenceReport({ format: "json" }),
      transport.calculatePermissionDiff({ targetContractId: ACTIVE_CONTRACT }),
      transport.revokePermissions({ contractId: ACTIVE_CONTRACT, ruleIds: [RULE] }),
    ]);
    results.forEach(expectLabelled);
    expect((await transport.getAppStatus()).provenance).toBe("mock");
    expect((await transport.getAuditHistory({})).items.every((e) => e.provenance === "simulated")).toBe(true);
  });

  it("returns clones, so mutating a result does not change later results", async () => {
    const transport = new MockTransport();
    const agents = await transport.listAgents();
    agents[0].displayName = "tampered";
    agents.pop();
    expect((await transport.listAgents()).map((a) => a.displayName)).not.toContain("tampered");
    expect((await transport.listAgents()).length).toBe(agents.length + 1);

    const status = await transport.getAppStatus();
    status.localModel.state = "ready";
    expect((await transport.getAppStatus()).localModel.state).toBe("disabled");
  });

  describe("subscribeEvents", () => {
    it("delivers every fixture event asynchronously as a security_event envelope", async () => {
      vi.useFakeTimers();
      const transport = new MockTransport();
      const total = (await transport.getAuditHistory({ limit: 200 })).items.length;
      const received: EventEnvelope[] = [];
      await transport.subscribeEvents({}, (event) => received.push(event));
      expect(received).toHaveLength(0);
      await vi.runAllTimersAsync();
      expect(received).toHaveLength(total);
      expect(received.every((e) => e.type === "security_event" && e.payload.provenance === "simulated")).toBe(true);
    });

    it("respects sessionId and category filters", async () => {
      vi.useFakeTimers();
      const transport = new MockTransport();
      const bySession: EventEnvelope[] = [];
      await transport.subscribeEvents({ sessionId: ACTIVE_SESSION }, (e) => bySession.push(e));
      const byCategory: EventEnvelope[] = [];
      await transport.subscribeEvents({ categories: ["approval"] }, (e) => byCategory.push(e));
      await vi.runAllTimersAsync();
      expect(bySession.length).toBeGreaterThan(0);
      expect(bySession.every((e) => e.type === "security_event" && e.payload.sessionId === ACTIVE_SESSION)).toBe(true);
      expect(byCategory.length).toBeGreaterThan(0);
      expect(byCategory.every((e) => e.type === "security_event" && e.payload.category === "approval")).toBe(true);
    });

    it("stops delivering once unsubscribed", async () => {
      vi.useFakeTimers();
      const transport = new MockTransport();
      const received: EventEnvelope[] = [];
      let unsubscribe = (): void => {};
      unsubscribe = await transport.subscribeEvents({}, (event) => {
        received.push(event);
        unsubscribe();
      });
      await vi.runAllTimersAsync();
      expect(received).toHaveLength(1);
    });
  });
});

describe("MockTransport sessions and live events", () => {
  afterEach(() => {
    vi.useRealTimers();
  });

  const RUNNING_STATES = ["starting", "active", "stopping"];
  const startArgs = { agentId: AGENT, contractId: ACTIVE_CONTRACT, workspaceRoot: "/ws/demo-project" };

  it("lists at most one running session, first, and it is the active fixture", async () => {
    const list = await new MockTransport().listSessions();
    expect(list.filter((s) => RUNNING_STATES.includes(s.state)).map((s) => s.id)).toEqual([ACTIVE_SESSION]);
    expect(list[0].id).toBe(ACTIVE_SESSION);
    expectLabelled(list);
  });

  it("refuses a start from a folder other than the current one", async () => {
    await expectCode(
      new MockTransport().startSession({ ...startArgs, workspaceRoot: "/ws/other" }),
      "invalid_argument",
    );
  });

  it("a start goes starting then active, and a stop goes stopping then stopped with a stop time", async () => {
    vi.useFakeTimers();
    const transport = new MockTransport();
    expect(await transport.stopSession({ sessionId: ACTIVE_SESSION })).toMatchObject({ state: "stopping" });
    await expectCode(transport.startSession(startArgs), "conflict");
    await vi.advanceTimersByTimeAsync(1000);
    const stopped = (await transport.listSessions())[0];
    expect(stopped).toMatchObject({ id: ACTIVE_SESSION, state: "stopped" });
    expect(stopped.stoppedAt).toBeDefined();

    const started = await transport.startSession(startArgs);
    expect(started.state).toBe("starting");
    await vi.advanceTimersByTimeAsync(1500);
    expect((await transport.listSessions())[0]).toMatchObject({ id: started.id, state: "active" });
  });

  it("live subscribers get session changes and session events, which history keeps", async () => {
    vi.useFakeTimers();
    const transport = new MockTransport();
    await transport.stopSession({ sessionId: ACTIVE_SESSION });
    await vi.runAllTimersAsync();
    const received: EventEnvelope[] = [];
    const unsubscribe = await transport.subscribeEvents({}, (event) => received.push(event));
    await vi.runAllTimersAsync();
    received.length = 0;

    const started = await transport.startSession(startArgs);
    await vi.advanceTimersByTimeAsync(1500);
    // Start: the session turns starting, its event arrives, then the timer makes it active.
    expect(received.map((e) => (e.type === "session_changed" ? e.payload.state : e.type))).toEqual([
      "starting",
      "security_event",
      "active",
    ]);
    const events = await transport.getAuditHistory({ sessionId: started.id });
    expect(events.items.map((e) => [e.category, e.provenance])).toEqual([["session", "mock"]]);
    expectLabelled(events);

    unsubscribe();
    await transport.stopSession({ sessionId: started.id });
    await vi.advanceTimersByTimeAsync(1000);
    expect(received).toHaveLength(3);
  });
});

describe("MockTransport calculatePermissionDiff", () => {
  const rule = (
    effect: PolicyRuleInput["effect"],
    actionKind: PolicyRuleInput["actionKind"],
    resource: string,
    enabled = true,
  ): PolicyRuleInput => ({ effect, actionKind, resource, enabled });
  const contract = (transport: MockTransport, name: string, rules: PolicyRuleInput[]) =>
    transport.createContract({ agentId: AGENT, name, rules, userConfirmed: true });
  const edgeRows = (graph: PermissionGraph) => graph.edges.map((e) => [e.from, e.to, e.effect, e.change]);
  const nodeRows = (graph: PermissionGraph) => graph.nodes.map((n) => [n.id, n.kind, n.label, n.change]);

  it("lists every enabled rule as added when there is no base, in sorted order, ignoring disabled rules", async () => {
    const transport = new MockTransport();
    // Input is deliberately unsorted.
    const target = await contract(transport, "target", [
      rule("allow", "network_connect", "api.example.com:443", false),
      rule("require_approval", "shell_exec", "git"),
      rule("deny", "file_delete", "/ws/tmp/**"),
      rule("allow", "file_read", "/ws/docs/**"),
    ]);

    const graph = await transport.calculatePermissionDiff({ targetContractId: target.id });

    expect(graph).toMatchObject({ contractId: target.id, provenance: "mock" });
    expect(graph.id).toMatch(/^grf_/);
    expect(graph.baseContractId).toBeNull();
    expect(edgeRows(graph)).toEqual([
      ["action:file_delete", "resource:/ws/tmp/**", "deny", "added"],
      ["action:file_read", "resource:/ws/docs/**", "allow", "added"],
      ["action:shell_exec", "resource:git", "require_approval", "added"],
    ]);
    expect(nodeRows(graph)).toEqual([
      ["action:file_delete", "action", "file_delete", "added"],
      ["action:file_read", "action", "file_read", "added"],
      ["action:shell_exec", "action", "shell_exec", "added"],
      ["resource:/ws/docs/**", "resource", "/ws/docs/**", "added"],
      ["resource:/ws/tmp/**", "resource", "/ws/tmp/**", "added"],
      ["resource:git", "resource", "git", "added"],
    ]);
    expect((await transport.calculatePermissionDiff({ targetContractId: target.id })).edges).toEqual(graph.edges);
  });

  it("flags added, removed and kept rules, and a shared node is unchanged when its edges disagree", async () => {
    const transport = new MockTransport();
    const base = await contract(transport, "base", [
      rule("allow", "file_read", "/ws/docs/**"),
      rule("allow", "file_write", "/ws/src/**"),
      rule("allow", "file_read", "/ws/shared/**"),
      rule("allow", "network_connect", "api.example.com:443", false),
    ]);
    const target = await contract(transport, "target", [
      rule("allow", "file_read", "/ws/docs/**"),
      rule("allow", "file_delete", "/ws/tmp/**"),
      rule("allow", "file_write", "/ws/shared/**"),
    ]);

    const graph = await transport.calculatePermissionDiff({ targetContractId: target.id, baseContractId: base.id });

    expect(graph).toMatchObject({ contractId: target.id, baseContractId: base.id });
    expect(edgeRows(graph)).toEqual([
      ["action:file_delete", "resource:/ws/tmp/**", "allow", "added"],
      ["action:file_read", "resource:/ws/docs/**", "allow", "unchanged"],
      ["action:file_read", "resource:/ws/shared/**", "allow", "removed"],
      ["action:file_write", "resource:/ws/shared/**", "allow", "added"],
      ["action:file_write", "resource:/ws/src/**", "allow", "removed"],
    ]);
    expect(nodeRows(graph)).toEqual([
      ["action:file_delete", "action", "file_delete", "added"],
      ["action:file_read", "action", "file_read", "unchanged"],
      ["action:file_write", "action", "file_write", "unchanged"],
      ["resource:/ws/docs/**", "resource", "/ws/docs/**", "unchanged"],
      ["resource:/ws/shared/**", "resource", "/ws/shared/**", "unchanged"],
      ["resource:/ws/src/**", "resource", "/ws/src/**", "removed"],
      ["resource:/ws/tmp/**", "resource", "/ws/tmp/**", "added"],
    ]);
  });

  it("treats a changed effect as the old edge removed plus the new edge added", async () => {
    const transport = new MockTransport();
    const base = await contract(transport, "base", [rule("allow", "file_read", "/ws/docs/**")]);
    const target = await contract(transport, "target", [rule("deny", "file_read", "/ws/docs/**")]);

    const graph = await transport.calculatePermissionDiff({ targetContractId: target.id, baseContractId: base.id });

    expect(edgeRows(graph)).toEqual([
      ["action:file_read", "resource:/ws/docs/**", "allow", "removed"],
      ["action:file_read", "resource:/ws/docs/**", "deny", "added"],
    ]);
    expect(nodeRows(graph)).toEqual([
      ["action:file_read", "action", "file_read", "unchanged"],
      ["resource:/ws/docs/**", "resource", "/ws/docs/**", "unchanged"],
    ]);
  });

  it("counts a rule that is disabled in the target as removed", async () => {
    const transport = new MockTransport();
    const base = await contract(transport, "base", [rule("allow", "file_read", "/ws/docs/**")]);
    const target = await contract(transport, "target", [rule("allow", "file_read", "/ws/docs/**", false)]);

    const graph = await transport.calculatePermissionDiff({ targetContractId: target.id, baseContractId: base.id });

    expect(edgeRows(graph)).toEqual([["action:file_read", "resource:/ws/docs/**", "allow", "removed"]]);
  });

  it("still checks both contract ids and rejects an unknown base", async () => {
    const transport = new MockTransport();
    const target = await contract(transport, "target", [rule("allow", "file_read", "/ws/docs/**")]);
    await expect(
      transport.calculatePermissionDiff({ targetContractId: target.id, baseContractId: "ctr_missing" }),
    ).rejects.toMatchObject({ code: "not_found" });
  });
});
