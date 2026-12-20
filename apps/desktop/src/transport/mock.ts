import type {
  ActionKind,
  Agent,
  AgentKind,
  AppStatus,
  ApprovalRequest,
  ApprovalStatus,
  CalculatePermissionDiffRequest,
  ConfigureLocalModelRequest,
  CreateContractRequest,
  Effect,
  ErrorCode,
  ErrorEnvelope,
  EventCategory,
  EventEnvelope,
  EvidenceReport,
  ExportEvidenceReportRequest,
  GenerateProposedContractRequest,
  GetAuditHistoryRequest,
  GetAuditHistoryResponse,
  ListApprovalsRequest,
  LocalModelStatus,
  PermissionGraph,
  PolicyRule,
  PolicyRuleInput,
  ProtectedSession,
  RegisterAgentRequest,
  ReportFormat,
  Resolution,
  ResolveApprovalRequest,
  RevokePermissionsRequest,
  RevokePermissionsResponse,
  SecurityContract,
  SecurityEvent,
  StartSessionRequest,
  StopSessionRequest,
  SubscribeEventsRequest,
  Transport,
  ValidateContractRequest,
  ValidateContractResponse,
  ValidationError,
} from "@sentinel/shared-types";
import agentFixtures from "../../../../tests/fixtures/Agent.json";
import appStatusFixtures from "../../../../tests/fixtures/AppStatus.json";
import approvalFixtures from "../../../../tests/fixtures/ApprovalRequest.json";
import contractFixtures from "../../../../tests/fixtures/SecurityContract.json";
import eventFixtures from "../../../../tests/fixtures/SecurityEvent.json";
import graphFixtures from "../../../../tests/fixtures/PermissionGraph.json";
import reportFixtures from "../../../../tests/fixtures/EvidenceReport.json";
import sessionFixtures from "../../../../tests/fixtures/ProtectedSession.json";

export const MOCK_TRANSPORT_MARKER = "SENTINEL_MOCK_TRANSPORT_9F3C";

// Closed value sets, typed as Records so the compiler flags any drift from the generated enums.
const AGENT_KINDS: Record<AgentKind, true> = { claude_code: true };
const EFFECTS: Record<Effect, true> = { allow: true, deny: true, require_approval: true };
const ACTION_KINDS: Record<ActionKind, true> = {
  file_read: true,
  file_write: true,
  file_delete: true,
  shell_exec: true,
  network_connect: true,
  mcp_call: true,
  secret_access: true,
};
const APPROVAL_STATUSES: Record<ApprovalStatus, true> = { pending: true, approved: true, denied: true, expired: true };
const EVENT_CATEGORIES: Record<EventCategory, true> = {
  session: true,
  contract: true,
  decision: true,
  approval: true,
  enforcement: true,
  integration: true,
  local_model: true,
  system: true,
};
const RESOLUTIONS: Record<Resolution, true> = { approve: true, deny: true };
const REPORT_FORMATS: Record<ReportFormat, true> = { json: true, markdown: true };

const CROCKFORD = "0123456789ABCDEFGHJKMNPQRSTVWXYZ";

const has = (set: Record<string, true>, value: unknown): boolean =>
  typeof value === "string" && Object.hasOwn(set, value);
const isText = (value: unknown): value is string => typeof value === "string" && value.trim() !== "";
const isOptionalText = (value: unknown): boolean => value === undefined || typeof value === "string";
const isTime = (value: unknown): boolean =>
  value === undefined || (typeof value === "string" && !Number.isNaN(Date.parse(value)));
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

/** Shape checks only. Content problems are reported as validation errors, not thrown. */
function ruleErrors(rules: unknown[]): ValidationError[] {
  return rules.flatMap((input, i): ValidationError[] => {
    const rule = (typeof input === "object" && input !== null ? input : {}) as Record<string, unknown>;
    const checks: [string, boolean][] = [
      ["effect", has(EFFECTS, rule.effect)],
      ["actionKind", has(ACTION_KINDS, rule.actionKind)],
      ["resource", isText(rule.resource)],
      ["enabled", typeof rule.enabled === "boolean"],
      ["description", isOptionalText(rule.description)],
    ];
    return checks
      .filter(([, ok]) => !ok)
      .map(([field]): ValidationError => ({
        path: `rules[${i}].${field}`,
        code: "invalid_argument",
        message: `${field} is missing or invalid`,
      }));
  });
}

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
export class MockTransport implements Transport {
  /** Read at runtime so the bundler keeps it. The release check greps built output for it. */
  readonly marker = MOCK_TRANSPORT_MARKER;

  private status: AppStatus = clone((appStatusFixtures as AppStatus[])[0]);
  private agents: Agent[] = clone(agentFixtures as Agent[]);
  private contracts: SecurityContract[] = clone(contractFixtures as SecurityContract[]);
  private sessions: ProtectedSession[] = clone(sessionFixtures as ProtectedSession[]);
  private approvals: ApprovalRequest[] = clone(approvalFixtures as ApprovalRequest[]);
  private events: SecurityEvent[] = clone(eventFixtures as SecurityEvent[]);
  private readonly graph: PermissionGraph = (graphFixtures as PermissionGraph[])[0];
  private readonly report: EvidenceReport = (reportFixtures as EvidenceReport[])[0];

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
    if (!has(AGENT_KINDS, req.kind) || !isText(req.displayName)) {
      fail("invalid_argument", "kind must be claude_code and displayName is required");
    }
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

  async createContract(req: CreateContractRequest): Promise<SecurityContract> {
    if (!isText(req.agentId) || !isText(req.name) || !Array.isArray(req.rules) || !isOptionalText(req.intent)) {
      fail("invalid_argument", "agentId, name and rules are required; intent must be text");
    }
    if (req.userConfirmed !== true) fail("approval_required", "creating a contract needs explicit user confirmation");
    this.need(this.agents, req.agentId, "agent");
    const errors = ruleErrors(req.rules);
    if (errors.length > 0) fail("contract_invalid", "rules failed validation", { errors });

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
    this.contracts.push(contract);
    return clone(contract);
  }

  async validateContract(req: ValidateContractRequest): Promise<ValidateContractResponse> {
    if (!isText(req.agentId) || !isText(req.name) || !Array.isArray(req.rules)) {
      fail("invalid_argument", "agentId, name and rules are required");
    }
    const errors = ruleErrors(req.rules);
    return { valid: errors.length === 0, errors };
  }

  async generateProposedContract(req: GenerateProposedContractRequest): Promise<SecurityContract> {
    if (!isText(req.agentId) || !isText(req.intent)) fail("invalid_argument", "agentId and intent are required");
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
    return clone(proposal);
  }

  async calculatePermissionDiff(req: CalculatePermissionDiffRequest): Promise<PermissionGraph> {
    if (!isText(req.targetContractId) || !isOptionalText(req.baseContractId)) {
      fail("invalid_argument", "targetContractId is required");
    }
    if (req.baseContractId !== undefined) this.need(this.contracts, req.baseContractId, "base contract");
    this.need(this.contracts, req.targetContractId, "target contract");
    return clone(this.graph);
  }

  async startSession(req: StartSessionRequest): Promise<ProtectedSession> {
    if (!isText(req.agentId) || !isText(req.contractId) || !isText(req.workspaceRoot)) {
      fail("invalid_argument", "agentId, contractId and workspaceRoot are required");
    }
    this.need(this.agents, req.agentId, "agent");
    const contract = this.need(this.contracts, req.contractId, "contract");
    if (contract.status !== "active") fail("contract_invalid", "contract is not active");
    // shortcut: the mock never verifies enforcement, so sessions are advisory, as in the fixtures.
    const session: ProtectedSession = {
      id: newId("ses_"),
      agentId: req.agentId,
      contractId: req.contractId,
      state: "starting",
      enforcementLevel: "advisory",
      platform: this.status.platform,
      workspaceRoot: req.workspaceRoot,
      provenance: "mock",
    };
    this.sessions.push(session);
    return clone(session);
  }

  async stopSession(req: StopSessionRequest): Promise<ProtectedSession> {
    const session = this.need(this.sessions, req.sessionId, "session");
    if (session.state !== "starting" && session.state !== "active") {
      fail("session_state_invalid", `cannot stop a session in state ${session.state}`);
    }
    session.state = "stopping";
    return clone(session);
  }

  async listApprovals(req: ListApprovalsRequest): Promise<ApprovalRequest[]> {
    if ((req.status !== undefined && !has(APPROVAL_STATUSES, req.status)) || !isOptionalText(req.sessionId)) {
      fail("invalid_argument", "invalid approval filter");
    }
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
    if (!has(RESOLUTIONS, req.resolution)) fail("invalid_argument", "resolution must be approve or deny");
    this.expireStale();
    const approval = this.need(this.approvals, req.approvalId, "approval");
    if (approval.status === "expired") fail("approval_expired", "the approval window has closed");
    if (approval.status !== "pending") fail("conflict", "approval is already resolved");
    approval.status = req.resolution === "approve" ? "approved" : "denied";
    approval.resolvedAt = nowIso();
    return clone(approval);
  }

  async revokePermissions(req: RevokePermissionsRequest): Promise<RevokePermissionsResponse> {
    const ruleIds = req.ruleIds;
    const idsOk =
      ruleIds === undefined || (Array.isArray(ruleIds) && ruleIds.length > 0 && ruleIds.every(isText));
    if (!isText(req.contractId) || !idsOk) fail("invalid_argument", "contractId is required; ruleIds must be non-empty");
    const contract = this.need(this.contracts, req.contractId, "contract");
    if (contract.status === "revoked") fail("conflict", "contract is already revoked");

    const targets =
      ruleIds === undefined
        ? contract.rules
        : [...new Set(ruleIds)].map((id) => this.need(contract.rules, id, "rule"));
    for (const rule of targets) rule.enabled = false;
    if (ruleIds === undefined) {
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
    const cursorOk = req.cursor === undefined || (typeof req.cursor === "string" && /^\d+$/.test(req.cursor));
    if (!Number.isInteger(limit) || limit < 1 || limit > 200 || !cursorOk) {
      fail("invalid_argument", "limit must be 1-200 and cursor must be a cursor from a previous page");
    }
    if (!isOptionalText(req.sessionId) || !isTime(req.from) || !isTime(req.to)) {
      fail("invalid_argument", "invalid audit filter");
    }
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
    if (!has(REPORT_FORMATS, req.format) || !isTime(req.from) || !isTime(req.to)) {
      fail("invalid_argument", "format must be json or markdown");
    }
    if (req.sessionIds !== undefined && !Array.isArray(req.sessionIds)) fail("invalid_argument", "sessionIds must be a list");
    for (const id of req.sessionIds ?? []) this.need(this.sessions, id, "session");
    return clone({ ...this.report, format: req.format });
  }

  async configureLocalModel(req: ConfigureLocalModelRequest): Promise<LocalModelStatus> {
    if (typeof req.enabled !== "boolean" || !isOptionalText(req.endpoint) || !isOptionalText(req.modelName)) {
      fail("invalid_argument", "enabled is required; endpoint and modelName must be text");
    }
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

  /** Delivers matching fixture events one per macrotask, in order. Resolves to an unsubscribe function. */
  async subscribeEvents(
    req: SubscribeEventsRequest,
    onEvent: (event: EventEnvelope) => void,
  ): Promise<() => void> {
    const categories = req.categories;
    const categoriesOk =
      categories === undefined ||
      (Array.isArray(categories) && categories.every((c) => has(EVENT_CATEGORIES, c)));
    if (!isOptionalText(req.sessionId) || !categoriesOk) fail("invalid_argument", "invalid event filter");

    const queue = clone(
      this.events.filter(
        (event) =>
          (req.sessionId === undefined || event.sessionId === req.sessionId) &&
          (categories === undefined || categories.includes(event.category)),
      ),
    );
    let closed = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const deliver = (): void => {
      const payload = queue.shift();
      if (closed || payload === undefined) return;
      onEvent({ type: "security_event", payload });
      if (queue.length > 0) timer = setTimeout(deliver, 0);
    };
    timer = setTimeout(deliver, 0);
    return () => {
      closed = true;
      clearTimeout(timer);
    };
  }
}
