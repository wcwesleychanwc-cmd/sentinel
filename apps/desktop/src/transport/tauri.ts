import { Channel, invoke } from "@tauri-apps/api/core";
import type {
  AiAccountStatus,
  ListAiAccountsRequest,
  Agent,
  AppStatus,
  ApprovalRequest,
  CalculatePermissionDiffRequest,
  ClearCloudKeyRequest,
  CloudModelStatus,
  ConfigureCloudModelRequest,
  ConfigureLocalModelRequest,
  CreateContractRequest,
  ErrorCode,
  ErrorEnvelope,
  EventEnvelope,
  EvidenceReport,
  ExportEvidenceReportRequest,
  GetAppStatusRequest,
  GetCloudModelStatusRequest,
  GetAuditHistoryRequest,
  GenerateProposedContractRequest,
  GetAuditHistoryResponse,
  GetLocalModelStatusRequest,
  GetWorkspaceRequest,
  ListAgentsRequest,
  ListApprovalsRequest,
  ListContractsRequest,
  ListSessionsRequest,
  LocalModelStatus,
  PermissionGraph,
  ProtectedSession,
  ResolveApprovalRequest,
  RevokePermissionsRequest,
  RevokePermissionsResponse,
  SecurityContract,
  SetWorkspaceRequest,
  StartSessionRequest,
  StopSessionRequest,
  SubscribeEventsRequest,
  ClearOutsideContentLockRequest,
  DrillReport,
  GetOutsideContentLockRequest,
  GetRuleUsageRequest,
  OutsideContentLock,
  RuleUsage,
  RunSafetyDrillRequest,
  TightenContractRequest,
  TightenContractResponse,
  Transport,
  ValidateContractRequest,
  ValidateContractResponse,
  ValidationError,
  WorkspaceStatus,
} from "@sentinel/shared-types";

const CODES: ReadonlySet<string> = new Set<ErrorCode>([
  "invalid_argument",
  "not_found",
  "conflict",
  "contract_invalid",
  "approval_required",
  "approval_expired",
  "session_state_invalid",
  "enforcement_unavailable",
  "unsupported_platform",
  "local_model_unavailable",
  "transport_unavailable",
  "internal",
]);

/** `details.errors` when every entry is a `{path,code,message}` of strings. Nothing else in `details` is kept. */
function fieldErrors(details: unknown): ValidationError[] | undefined {
  const errors = (details as { errors?: unknown } | null | undefined)?.errors;
  if (!Array.isArray(errors)) return undefined;
  const out: ValidationError[] = [];
  for (const entry of errors) {
    const { path, code, message } = (entry ?? {}) as { path?: unknown; code?: unknown; message?: unknown };
    if (typeof path !== "string" || typeof code !== "string" || typeof message !== "string") return undefined;
    out.push({ path, code: code as ErrorCode, message });
  }
  return out;
}

/** Keeps a real ErrorEnvelope from the backend; anything else becomes a generic error, never echoed. */
function toEnvelope(error: unknown): ErrorEnvelope {
  if (typeof error === "object" && error !== null) {
    const { code, message, details } = error as { code?: unknown; message?: unknown; details?: unknown };
    if (typeof code === "string" && CODES.has(code) && typeof message === "string") {
      const errors = fieldErrors(details);
      return { code: code as ErrorCode, message, ...(errors === undefined ? {} : { details: { errors } }) };
    }
  }
  return { code: "internal", message: "Unexpected error" };
}

async function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(command, args);
  } catch (error) {
    throw toEnvelope(error);
  }
}

const notYet = (): Promise<never> =>
  Promise.reject({
    code: "transport_unavailable",
    message: "Not available in this build yet.",
  } satisfies ErrorEnvelope);

/** The Tauri shell backs status, approvals, audit history, evidence export, contracts, proposals, the local model, cloud models and their keys, the safety drill, the outside-content lock, rule usage, the workspace, sessions and the event stream; agent registration is unavailable. */
export class TauriTransport implements Transport {
  getAppStatus(_req: GetAppStatusRequest): Promise<AppStatus> {
    return call("get_app_status");
  }
  listApprovals(req: ListApprovalsRequest): Promise<ApprovalRequest[]> {
    return call("list_approvals", { request: req });
  }
  resolveApproval(req: ResolveApprovalRequest): Promise<ApprovalRequest> {
    return call("resolve_approval", { request: req });
  }

  getAuditHistory(req: GetAuditHistoryRequest): Promise<GetAuditHistoryResponse> {
    return call("get_audit_history", { request: req });
  }
  exportEvidenceReport(req: ExportEvidenceReportRequest): Promise<EvidenceReport> {
    return call("export_evidence_report", { request: req });
  }
  listContracts(req: ListContractsRequest): Promise<SecurityContract[]> {
    return call("list_contracts", { request: req });
  }
  revokePermissions(req: RevokePermissionsRequest): Promise<RevokePermissionsResponse> {
    return call("revoke_permissions", { request: req });
  }

  listAgents(_req: ListAgentsRequest): Promise<Agent[]> {
    return call("list_agents");
  }
  createContract(req: CreateContractRequest): Promise<SecurityContract> {
    return call("create_contract", { request: req });
  }
  validateContract(req: ValidateContractRequest): Promise<ValidateContractResponse> {
    return call("validate_contract", { request: req });
  }
  generateProposedContract(req: GenerateProposedContractRequest): Promise<SecurityContract> {
    return call("generate_proposed_contract", { request: req });
  }
  calculatePermissionDiff(req: CalculatePermissionDiffRequest): Promise<PermissionGraph> {
    return call("calculate_permission_diff", { request: req });
  }
  configureLocalModel(req: ConfigureLocalModelRequest): Promise<LocalModelStatus> {
    return call("configure_local_model", { request: req });
  }
  getLocalModelStatus(_req: GetLocalModelStatusRequest): Promise<LocalModelStatus> {
    return call("get_local_model_status");
  }

  listAiAccounts(_req: ListAiAccountsRequest): Promise<AiAccountStatus[]> {
    return call("list_ai_accounts");
  }

  configureCloudModel(req: ConfigureCloudModelRequest): Promise<CloudModelStatus> {
    return call("configure_cloud_model", { request: req });
  }
  getCloudModelStatus(_req: GetCloudModelStatusRequest): Promise<CloudModelStatus[]> {
    return call("get_cloud_model_status");
  }
  clearCloudKey(req: ClearCloudKeyRequest): Promise<CloudModelStatus> {
    return call("clear_cloud_key", { request: req });
  }

  runSafetyDrill(_req: RunSafetyDrillRequest): Promise<DrillReport> {
    return call("run_safety_drill");
  }
  tightenContract(req: TightenContractRequest): Promise<TightenContractResponse> {
    return call("tighten_contract", { request: req });
  }
  getOutsideContentLock(_req: GetOutsideContentLockRequest): Promise<OutsideContentLock> {
    return call("get_outside_content_lock");
  }
  clearOutsideContentLock(req: ClearOutsideContentLockRequest): Promise<OutsideContentLock> {
    return call("clear_outside_content_lock", { request: req });
  }
  getRuleUsage(req: GetRuleUsageRequest): Promise<RuleUsage> {
    return call("get_rule_usage", { request: req });
  }

  getWorkspace(_req: GetWorkspaceRequest): Promise<WorkspaceStatus> {
    return call("get_workspace");
  }
  setWorkspace(req: SetWorkspaceRequest): Promise<WorkspaceStatus> {
    return call("set_workspace", { request: req });
  }
  listSessions(_req: ListSessionsRequest): Promise<ProtectedSession[]> {
    return call("list_sessions");
  }
  startSession(req: StartSessionRequest): Promise<ProtectedSession> {
    return call("start_session", { request: req });
  }
  stopSession(req: StopSessionRequest): Promise<ProtectedSession> {
    return call("stop_session", { request: req });
  }

  // The handler checks `open` on every message, so nothing is delivered once the stop function has run.
  async subscribeEvents(
    req: SubscribeEventsRequest,
    onEvent: (event: EventEnvelope) => void,
  ): Promise<() => void> {
    let open = true;
    const channel = new Channel<EventEnvelope>((event) => {
      if (open) onEvent(event);
    });
    let id: number;
    try {
      id = await call<number>("subscribe_events", { request: req, channel });
    } catch (error) {
      open = false;
      throw error;
    }
    return () => {
      if (!open) return;
      open = false;
      // The stream is already closed here, so a failed unsubscribe changes nothing the user can see.
      void call("unsubscribe_events", { id }).catch(() => undefined);
    };
  }

  registerAgent = notYet;
}
