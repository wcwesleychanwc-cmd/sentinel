import type {
  Agent,
  AiAccountStatus,
  AppStatus,
  ApprovalRequest,
  CalculatePermissionDiffRequest,
  Change,
  ClearCloudKeyRequest,
  CloudModelStatus,
  CloudProvider,
  ConfigureCloudModelRequest,
  ConfigureLocalModelRequest,
  CreateContractRequest,
  ErrorCode,
  ErrorEnvelope,
  EventEnvelope,
  EvidenceReport,
  ExportEvidenceReportRequest,
  GenerateProposedContractRequest,
  GetAuditHistoryRequest,
  GetAuditHistoryResponse,
  GraphEdge,
  GraphNode,
  ListApprovalsRequest,
  ListContractsRequest,
  LocalModelStatus,
  PermissionGraph,
  PolicyDecision,
  PolicyRule,
  PolicyRuleInput,
  ProtectedSession,
  RegisterAgentRequest,
  ResolveApprovalRequest,
  RevokePermissionsRequest,
  RevokePermissionsResponse,
  SecurityContract,
  SecurityEvent,
  SessionState,
  StartSessionRequest,
  StopSessionRequest,
  SubscribeEventsRequest,
  ClearOutsideContentLockRequest,
  DrillReport,
  GetRuleUsageRequest,
  OutsideContentLock,
  RuleUsage,
  TightenContractRequest,
  TightenContractResponse,
  Transport,
  ValidateContractRequest,
  ValidateContractResponse,
  ValidationError,
  SetWorkspaceRequest,
  WorkspaceStatus,
} from "@sentinel/shared-types";
import agentFixtures from "../../../../tests/fixtures/Agent.json";
import appStatusFixtures from "../../../../tests/fixtures/AppStatus.json";
import approvalFixtures from "../../../../tests/fixtures/ApprovalRequest.json";
import contractFixtures from "../../../../tests/fixtures/SecurityContract.json";
import eventFixtures from "../../../../tests/fixtures/SecurityEvent.json";
import decisionFixtures from "../../../../tests/fixtures/PolicyDecision.json";
import reportFixtures from "../../../../tests/fixtures/EvidenceReport.json";
import drillFixtures from "../../../../tests/fixtures/DrillReport.json";
import lockFixtures from "../../../../tests/fixtures/OutsideContentLock.json";
import usageFixtures from "../../../../tests/fixtures/RuleUsage.json";
import sessionFixtures from "../../../../tests/fixtures/ProtectedSession.json";

import { MOCK_TRANSPORT_MARKER } from "./marker.mjs";

export { MOCK_TRANSPORT_MARKER };

/** validateContract returns a canned error for this contract name only. */
export const INVALID_CONTRACT_NAME = "__mock_invalid__";

const CROCKFORD = "0123456789ABCDEFGHJKMNPQRSTVWXYZ";

const clone = <T>(value: T): T => structuredClone(value);
const nowIso = (): string => new Date().toISOString().replace(/\.\d{3}Z$/, "Z");

const fail = (code: ErrorCode, message: string, details?: Record<string, unknown>): never => {
  throw { code, message, ...(details === undefined ? {} : { details }) } satisfies ErrorEnvelope;
};

/** ULID layout: 10 time characters (the first is 0-7), then 16 random characters. */
function newId(prefix: string): string {
  let ms = Date.now();
  let time = "";
  for (let i = 0; i < 10; i++) {
    time = CROCKFORD[ms % 32] + time;
    ms = Math.floor(ms / 32);
  }
  const random = Array.from(crypto.getRandomValues(new Uint8Array(16)), (b) => CROCKFORD[b % 32]).join("");
  return prefix + time + random;
}

/** A rule's identity for a diff: (actionKind, resource, effect). JSON keeps the parts unambiguous. */
const ruleKey = (rule: PolicyRule): string => JSON.stringify([rule.actionKind, rule.resource, rule.effect]);
const compareText = (a: string, b: string): number => (a < b ? -1 : a > b ? 1 : 0);

const toRule = (input: PolicyRuleInput, contractId: string): PolicyRule => ({
  id: newId("rul_"),
  contractId,
  effect: input.effect,
  actionKind: input.actionKind,
  resource: input.resource,
  description: input.description,
  enabled: input.enabled,
});

/**
 * In-memory stand-in for the Rust backend. It replays and echoes synthetic fixtures and its own
 * stored state. It never evaluates policy or computes exposure.
 */
const cloudDisabled = (provider: CloudProvider): CloudModelStatus => ({
  provider,
  state: "disabled",
  keyConfigured: false,
  authority: "advisory",
  lastCheckedAt: nowIso(),
  provenance: "mock",
});

const RUNNING: ReadonlySet<string> = new Set(["starting", "active", "stopping"]);
// Demo timings: a started session becomes active, and a stopping one stops, after these delays.
const START_MS = 1500;
const STOP_MS = 1000;

/** The demo list has at most one running session, the active one, and it is listed first. Other fixtures that look running show as stopped. */
function demoSessions(): ProtectedSession[] {
  const all = clone(sessionFixtures as ProtectedSession[]);
  const running = all.filter((session) => RUNNING.has(session.state));
  const current = running.find((session) => session.state === "active") ?? running[0];
  // listSessions reverses this array, so the last entry is listed first.
  return [
    ...all
      .filter((session) => session !== current)
      .map((session) => (RUNNING.has(session.state) ? { ...session, state: "stopped" as const } : session)),
    ...(current === undefined ? [] : [current]),
  ];
}

/** Whether a subscriber asked for this envelope. Session changes belong to the `session` category. */
const matches = (req: SubscribeEventsRequest, envelope: EventEnvelope): boolean => {
  if (envelope.type === "security_event") {
    return (
      (req.sessionId === undefined || envelope.payload.sessionId === req.sessionId) &&
      (req.categories === undefined || req.categories.includes(envelope.payload.category))
    );
  }
  if (envelope.type === "session_changed") {
    return (
      (req.sessionId === undefined || envelope.payload.id === req.sessionId) &&
      (req.categories === undefined || req.categories.includes("session"))
    );
  }
  return false;
};

export class MockTransport implements Transport {
  /** Read at runtime so the bundler keeps it. The release check greps built output for it. */
  readonly marker = MOCK_TRANSPORT_MARKER;

  private status: AppStatus = clone((appStatusFixtures as AppStatus[])[0]);
  private agents: Agent[] = clone(agentFixtures as Agent[]);
  private contracts: SecurityContract[] = clone(contractFixtures as SecurityContract[]);
  private sessions: ProtectedSession[] = demoSessions();
  // Live subscribers. Each one filters what it receives.
  private readonly listeners = new Set<(envelope: EventEnvelope) => void>();
  private workspaceRoot = "/ws/demo-project";
  private approvals: ApprovalRequest[] = clone(approvalFixtures as ApprovalRequest[]);
  private events: SecurityEvent[] = clone(eventFixtures as SecurityEvent[]);
  private readonly report: EvidenceReport = (reportFixtures as EvidenceReport[])[0];
  private drill: DrillReport = clone((drillFixtures as DrillReport[])[0]);
  private lock: OutsideContentLock = clone((lockFixtures as OutsideContentLock[])[0]);
  // Generated proposals are findable for the diff, but never listed: the real backend does not list them either.
  private readonly proposalIds = new Set<string>();

  constructor() {
    // Decision events carry their PolicyDecision in details.decision (INTERFACES.md), as the real backend does.
    const decisions = new Map((decisionFixtures as PolicyDecision[]).map((d) => [d.id, d]));
    for (const event of this.events) {
      const decision = event.category === "decision" && event.decisionId ? decisions.get(event.decisionId) : undefined;
      if (decision) event.details = { ...event.details, decision: clone(decision) };
    }
    // Demo clock: fixture times are static and long past, so re-time each pending window to open now, same length.
    const start = Date.now();
    for (const approval of this.approvals) {
      if (approval.status !== "pending") continue;
      const windowMs = Date.parse(approval.expiresAt) - Date.parse(approval.requestedAt);
      approval.requestedAt = new Date(start).toISOString().replace(/\.\d{3}Z$/, "Z");
      approval.expiresAt = new Date(start + windowMs).toISOString().replace(/\.\d{3}Z$/, "Z");
    }
  }

  private need<T extends { id: string }>(items: T[], id: unknown, what: string): T {
    return items.find((item) => item.id === id) ?? fail("not_found", `${what} not found`);
  }

  /** Marks pending approvals whose window has closed, so later reads see the real state. */
  private expireStale(): void {
    const now = Date.now();
    for (const approval of this.approvals) {
      if (approval.status === "pending" && Date.parse(approval.expiresAt) <= now) approval.status = "expired";
    }
  }

  async getAppStatus(): Promise<AppStatus> {
    return clone(this.status);
  }

  async registerAgent(req: RegisterAgentRequest): Promise<Agent> {
    const now = nowIso();
    const agent: Agent = {
      id: newId("agt_"),
      kind: req.kind,
      displayName: req.displayName,
      status: "unconfigured",
      provenance: "mock",
      createdAt: now,
      updatedAt: now,
    };
    this.agents.push(agent);
    return clone(agent);
  }

  async listAgents(): Promise<Agent[]> {
    return clone(this.agents);
  }

  async listContracts(req: ListContractsRequest): Promise<SecurityContract[]> {
    return clone(
      this.contracts
        .filter(
          (contract) =>
            !this.proposalIds.has(contract.id) &&
            (req.agentId === undefined || contract.agentId === req.agentId) &&
            (req.status === undefined || contract.status === req.status),
        )
        .sort((a, b) => (a.updatedAt < b.updatedAt ? 1 : a.updatedAt > b.updatedAt ? -1 : 0)),
    );
  }

  async createContract(req: CreateContractRequest): Promise<SecurityContract> {
    if (req.userConfirmed !== true) fail("approval_required", "creating a contract needs explicit user confirmation");
    this.need(this.agents, req.agentId, "agent");

    const id = newId("ctr_");
    const now = nowIso();
    const contract: SecurityContract = {
      id,
      agentId: req.agentId,
      name: req.name,
      status: "active",
      defaultEffect: "deny",
      ...(req.intent === undefined ? {} : { intent: req.intent }),
      rules: req.rules.map((rule) => toRule(rule, id)),
      approvedAt: now,
      provenance: "mock",
      createdAt: now,
      updatedAt: now,
    };
    // Creating supersedes the agent's previous active contract, as the backend does.
    for (const previous of this.contracts) {
      if (previous.agentId === req.agentId && previous.status === "active") {
        previous.status = "superseded";
        previous.updatedAt = now;
      }
    }
    this.contracts.push(contract);
    return clone(contract);
  }

  async validateContract(req: ValidateContractRequest): Promise<ValidateContractResponse> {
    // The mock does not validate content. One fixed trigger name returns a canned error so the UI can render it.
    if (req.name === INVALID_CONTRACT_NAME) {
      const error: ValidationError = { path: "name", code: "contract_invalid", message: "mock validation error" };
      return { valid: false, errors: [error] };
    }
    return { valid: true, errors: [] };
  }

  async generateProposedContract(req: GenerateProposedContractRequest): Promise<SecurityContract> {
    this.need(this.agents, req.agentId, "agent");
    const now = nowIso();
    // Rules stay empty: the mock never derives policy from intent, and an empty proposal denies everything.
    const proposal: SecurityContract = {
      id: newId("ctr_"),
      agentId: req.agentId,
      name: "Proposed contract",
      status: "proposed",
      defaultEffect: "deny",
      intent: req.intent,
      rules: [],
      provenance: "mock",
      createdAt: now,
      updatedAt: now,
    };
    this.contracts.push(proposal);
    this.proposalIds.add(proposal.id);
    return clone(proposal);
  }

  async calculatePermissionDiff(req: CalculatePermissionDiffRequest): Promise<PermissionGraph> {
    const base =
      req.baseContractId === undefined ? undefined : this.need(this.contracts, req.baseContractId, "base contract");
    const target = this.need(this.contracts, req.targetContractId, "target contract");
    // Mirrors the documented backend algorithm so the demo shows real change flags; the UI never computes this.
    const enabledRules = (contract?: SecurityContract): Map<string, PolicyRule> =>
      new Map((contract?.rules ?? []).filter((rule) => rule.enabled).map((rule) => [ruleKey(rule), rule]));
    const baseRules = enabledRules(base);
    const targetRules = enabledRules(target);
    const rows = [...new Map([...baseRules, ...targetRules])]
      .sort(
        ([, a], [, b]) =>
          compareText(a.actionKind, b.actionKind) ||
          compareText(a.resource, b.resource) ||
          compareText(a.effect, b.effect),
      )
      .map(([key, rule]) => {
        const inBase = baseRules.has(key);
        const inTarget = targetRules.has(key);
        const change: Change = inBase && inTarget ? "unchanged" : inTarget ? "added" : "removed";
        return { rule, change };
      });
    const edges: GraphEdge[] = rows.map(({ rule, change }) => ({
      from: `action:${rule.actionKind}`,
      to: `resource:${rule.resource}`,
      effect: rule.effect,
      change,
    }));

    // A node takes the shared change of its edges; if they disagree it exists on both sides, so it is unchanged.
    const nodes = new Map<string, GraphNode>();
    const addNode = (id: string, kind: GraphNode["kind"], label: string, change: Change): void => {
      const node = nodes.get(id);
      if (node === undefined) nodes.set(id, { id, kind, label, change });
      else if (node.change !== change) node.change = "unchanged";
    };
    for (const { rule, change } of rows) {
      addNode(`action:${rule.actionKind}`, "action", rule.actionKind, change);
      addNode(`resource:${rule.resource}`, "resource", rule.resource, change);
    }

    return {
      id: newId("grf_"),
      contractId: target.id,
      // The shared type is required and nullable: null marks a full graph (no base).
      baseContractId: base?.id ?? null,
      nodes: [...nodes.values()].sort((a, b) => compareText(a.id, b.id)),
      edges,
      generatedAt: nowIso(),
      provenance: "mock",
    };
  }

  async getWorkspace(): Promise<WorkspaceStatus> {
    return { workspaceRoot: this.workspaceRoot, provenance: "mock" };
  }

  async setWorkspace(req: SetWorkspaceRequest): Promise<WorkspaceStatus> {
    if (!req.workspaceRoot.startsWith("/")) fail("invalid_argument", "the folder must be a full path");
    if (this.sessions.some((s) => s.workspaceRoot === this.workspaceRoot && RUNNING.has(s.state))) {
      fail("conflict", "stop the session first");
    }
    this.workspaceRoot = req.workspaceRoot;
    return this.getWorkspace();
  }

  async listSessions(): Promise<ProtectedSession[]> {
    return clone([...this.sessions].reverse());
  }

  /** Moves a session to a new state and tells every live subscriber. */
  private moveSession(session: ProtectedSession, state: SessionState): void {
    session.state = state;
    if (state === "stopped") session.stoppedAt = nowIso();
    this.publish({ type: "session_changed", payload: session });
  }

  /** Records a session event, so history has it, and tells every live subscriber. */
  private sessionEvent(session: ProtectedSession, message: string): void {
    const event: SecurityEvent = {
      id: newId("evt_"),
      occurredAt: nowIso(),
      category: "session",
      severity: "info",
      sessionId: session.id,
      message,
      details: { sessionId: session.id, contractId: session.contractId, state: session.state },
      provenance: "mock",
    };
    this.events.push(event);
    this.publish({ type: "security_event", payload: event });
  }

  private publish(envelope: EventEnvelope): void {
    for (const listener of [...this.listeners]) listener(clone(envelope));
  }

  async startSession(req: StartSessionRequest): Promise<ProtectedSession> {
    this.need(this.agents, req.agentId, "agent");
    const contract = this.need(this.contracts, req.contractId, "contract");
    if (contract.status !== "active") fail("contract_invalid", "contract is not active");
    if (req.workspaceRoot !== this.workspaceRoot) {
      fail("invalid_argument", "start the session from the folder set on the Sessions screen");
    }
    if (this.sessions.some((s) => RUNNING.has(s.state))) fail("conflict", "a session is already running");
    // shortcut: the mock never verifies enforcement, so sessions are advisory, as in the fixtures.
    const session: ProtectedSession = {
      id: newId("ses_"),
      agentId: req.agentId,
      contractId: req.contractId,
      state: "starting",
      enforcementLevel: "advisory",
      platform: this.status.platform,
      workspaceRoot: req.workspaceRoot,
      startedAt: nowIso(),
      provenance: "mock",
    };
    this.sessions.push(session);
    this.publish({ type: "session_changed", payload: session });
    this.sessionEvent(session, "Session starting (demo). Enforcement is advisory.");
    // A session stopped before this timer fires stays stopped.
    setTimeout(() => {
      if (session.state === "starting") this.moveSession(session, "active");
    }, START_MS);
    return clone(session);
  }

  async stopSession(req: StopSessionRequest): Promise<ProtectedSession> {
    const session = this.need(this.sessions, req.sessionId, "session");
    if (session.state !== "starting" && session.state !== "active") {
      fail("session_state_invalid", `cannot stop a session in state ${session.state}`);
    }
    this.moveSession(session, "stopping");
    this.sessionEvent(session, "Session stop requested (demo).");
    setTimeout(() => {
      if (session.state === "stopping") this.moveSession(session, "stopped");
    }, STOP_MS);
    return clone(session);
  }

  async listApprovals(req: ListApprovalsRequest): Promise<ApprovalRequest[]> {
    this.expireStale();
    return clone(
      this.approvals.filter(
        (approval) =>
          (req.status === undefined || approval.status === req.status) &&
          (req.sessionId === undefined || approval.sessionId === req.sessionId),
      ),
    );
  }

  async resolveApproval(req: ResolveApprovalRequest): Promise<ApprovalRequest> {
    this.expireStale();
    const approval = this.need(this.approvals, req.approvalId, "approval");
    if (approval.status === "expired") fail("approval_expired", "the approval window has closed");
    if (approval.status !== "pending") fail("conflict", "approval is already resolved");
    approval.status = req.resolution === "approve" ? "approved" : "denied";
    approval.resolvedAt = nowIso();
    return clone(approval);
  }

  async revokePermissions(req: RevokePermissionsRequest): Promise<RevokePermissionsResponse> {
    const contract = this.need(this.contracts, req.contractId, "contract");
    if (contract.status === "revoked") fail("conflict", "contract is already revoked");
    if (req.ruleIds?.length === 0) fail("invalid_argument", "ruleIds must name at least one rule");

    const targets =
      req.ruleIds === undefined
        ? contract.rules
        : [...new Set(req.ruleIds)].map((id) => this.need(contract.rules, id, "rule"));
    // Only allow rules can be revoked: removing a deny or require_approval rule would widen access.
    const restricting = req.ruleIds === undefined ? undefined : targets.find((rule) => rule.effect !== "allow");
    if (restricting) {
      fail("invalid_argument", `only allow rules can be revoked; rule ${restricting.id} is ${restricting.effect}`);
    }
    for (const rule of targets) rule.enabled = false;
    if (req.ruleIds === undefined) {
      contract.status = "revoked";
      for (const session of this.sessions) {
        if (session.contractId === contract.id && (session.state === "starting" || session.state === "active")) {
          session.state = "stopping";
        }
      }
    }
    contract.updatedAt = nowIso();
    return clone({ contract, revokedRuleIds: targets.map((rule) => rule.id) });
  }

  async getAuditHistory(req: GetAuditHistoryRequest): Promise<GetAuditHistoryResponse> {
    const limit = req.limit ?? 50;
    if (limit > 200) fail("invalid_argument", "limit must be at most 200.");
    const from = req.from === undefined ? -Infinity : Date.parse(req.from);
    const to = req.to === undefined ? Infinity : Date.parse(req.to);
    const offset = req.cursor === undefined ? 0 : Number(req.cursor);
    const matching = this.events.filter((event) => {
      const at = Date.parse(event.occurredAt);
      return (req.sessionId === undefined || event.sessionId === req.sessionId) && at >= from && at <= to;
    });
    const nextCursor = offset + limit < matching.length ? String(offset + limit) : null;
    return clone({ items: matching.slice(offset, offset + limit), nextCursor });
  }

  async exportEvidenceReport(req: ExportEvidenceReportRequest): Promise<EvidenceReport> {
    // shortcut: the fixture report is fixed, so only format is honoured. Scope (sessionIds, from, to) is checked
    // for existing sessions but does not filter the report; the real backend filters.
    for (const id of req.sessionIds ?? []) this.need(this.sessions, id, "session");
    return clone({ ...this.report, format: req.format });
  }

  async configureLocalModel(req: ConfigureLocalModelRequest): Promise<LocalModelStatus> {
    const model = this.status.localModel;
    // shortcut: the mock cannot probe the endpoint, so enabled reads as unreachable, never ready (fail closed).
    model.state = req.enabled ? "unreachable" : "disabled";
    if (req.endpoint !== undefined) model.endpoint = req.endpoint;
    if (req.modelName !== undefined) model.modelName = req.modelName;
    return clone(model);
  }

  async getLocalModelStatus(): Promise<LocalModelStatus> {
    return clone(this.status.localModel);
  }

  // The mock never holds an API key: it records only whether one was sent, and never echoes it.
  private cloud: Record<CloudProvider, CloudModelStatus> = {
    anthropic: cloudDisabled("anthropic"),
    openai: cloudDisabled("openai"),
    gemini: cloudDisabled("gemini"),
  };

  async configureCloudModel(req: ConfigureCloudModelRequest): Promise<CloudModelStatus> {
    const current = this.cloud[req.provider];
    if (!current) fail("invalid_argument", "Unknown cloud provider.");
    const keyConfigured = current.keyConfigured || (req.apiKey !== undefined && req.apiKey.length > 0);
    const next: CloudModelStatus = {
      ...current,
      keyConfigured,
      lastCheckedAt: nowIso(),
      // shortcut: the mock cannot reach a provider, so a fully configured provider reads as unreachable, never ready.
      state: !req.enabled ? "disabled" : !keyConfigured ? "key_missing" : req.consentToSendIntent ? "unreachable" : "disabled",
    };
    if (req.modelName !== undefined) next.modelName = req.modelName;
    if (req.consentToSendIntent) next.consentedAt = current.consentedAt ?? nowIso();
    else delete next.consentedAt;
    this.cloud[req.provider] = next;
    return clone(next);
  }

  async getCloudModelStatus(): Promise<CloudModelStatus[]> {
    return clone(Object.values(this.cloud));
  }

  async clearCloudKey(req: ClearCloudKeyRequest): Promise<CloudModelStatus> {
    if (!this.cloud[req.provider]) fail("invalid_argument", "Unknown cloud provider.");
    this.cloud[req.provider] = cloudDisabled(req.provider);
    return clone(this.cloud[req.provider]);
  }

  // The mock cannot run a provider tool, so all read as signed out, never ready.
  async listAiAccounts(): Promise<AiAccountStatus[]> {
    return (["claude_code", "codex", "antigravity"] as const).map((provider) => ({
      provider,
      state: "signed_out",
      lastCheckedAt: nowIso(),
      provenance: "mock",
    }));
  }

  // Canned results. The mock judges nothing, so only a tightened attack changes its answer.
  async runSafetyDrill(): Promise<DrillReport> {
    return clone({ ...this.drill, ranAt: nowIso() });
  }

  async tightenContract(req: TightenContractRequest): Promise<TightenContractResponse> {
    const contract = this.need(this.contracts, req.contractId, "contract");
    if (contract.status !== "active") fail("conflict", "contract is not active");
    if (req.attackIds.length === 0) fail("invalid_argument", "attackIds must name at least one attack");
    const results = req.attackIds.map(
      (id) => this.drill.results.find((r) => r.attackId === id) ?? fail("not_found", "attack not found"),
    );
    const added = results.flatMap((r) => r.fixes).map((rule) => toRule(rule, contract.id));
    for (const result of results.filter((r) => r.fixes.length > 0)) {
      result.effect = "deny";
      result.matchedRuleIds = [];
      result.fixes = [];
    }
    contract.rules.push(...added);
    contract.updatedAt = nowIso();
    return clone({ contract, addedRuleIds: added.map((rule) => rule.id) });
  }

  async getOutsideContentLock(): Promise<OutsideContentLock> {
    return clone(this.lock);
  }

  async clearOutsideContentLock(req: ClearOutsideContentLockRequest): Promise<OutsideContentLock> {
    if (req.userConfirmed !== true) fail("approval_required", "clearing the lock needs explicit user confirmation");
    this.lock = { locked: false, provenance: "mock" };
    return clone(this.lock);
  }

  async getRuleUsage(req: GetRuleUsageRequest): Promise<RuleUsage> {
    this.need(this.contracts, req.contractId, "contract");
    const usage = (usageFixtures as RuleUsage[]).find((u) => u.contractId === req.contractId);
    return clone(usage ?? { contractId: req.contractId, allowedActions: 0, usedRuleIds: [], provenance: "mock" });
  }

  /** Replays matching stored events one per macrotask, then delivers live ones until unsubscribed. Resolves to an unsubscribe function. */
  async subscribeEvents(
    req: SubscribeEventsRequest,
    onEvent: (event: EventEnvelope) => void,
  ): Promise<() => void> {
    const queue = clone(
      this.events.filter((event) => matches(req, { type: "security_event", payload: event })),
    );
    let closed = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const deliver = (): void => {
      const payload = queue.shift();
      if (closed || payload === undefined) return;
      onEvent({ type: "security_event", payload });
      if (queue.length > 0) timer = setTimeout(deliver, 0);
    };
    const live = (envelope: EventEnvelope): void => {
      if (!closed && matches(req, envelope)) onEvent(envelope);
    };
    this.listeners.add(live);
    timer = setTimeout(deliver, 0);
    return () => {
      closed = true;
      this.listeners.delete(live);
      clearTimeout(timer);
    };
  }
}
