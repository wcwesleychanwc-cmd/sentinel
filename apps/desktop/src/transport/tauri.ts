import { invoke } from "@tauri-apps/api/core";
import type {
  AppStatus,
  ApprovalRequest,
  ErrorCode,
  ErrorEnvelope,
  EvidenceReport,
  ExportEvidenceReportRequest,
  GetAppStatusRequest,
  GetAuditHistoryRequest,
  GetAuditHistoryResponse,
  ListApprovalsRequest,
  ListContractsRequest,
  ResolveApprovalRequest,
  RevokePermissionsRequest,
  RevokePermissionsResponse,
  SecurityContract,
  Transport,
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

/** Keeps a real ErrorEnvelope from the backend; anything else becomes a generic error, never echoed. */
function toEnvelope(error: unknown): ErrorEnvelope {
  if (typeof error === "object" && error !== null) {
    const { code, message } = error as { code?: unknown; message?: unknown };
    if (typeof code === "string" && CODES.has(code) && typeof message === "string") {
      return { code: code as ErrorCode, message };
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

/** The Tauri shell backs status, approvals, audit history, evidence export, the contract list and permission revoke; every other operation is unavailable. */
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

  registerAgent = notYet;
  listAgents = notYet;
  createContract = notYet;
  validateContract = notYet;
  generateProposedContract = notYet;
  calculatePermissionDiff = notYet;
  startSession = notYet;
  stopSession = notYet;
  configureLocalModel = notYet;
  getLocalModelStatus = notYet;
  configureCloudModel = notYet;
  getCloudModelStatus = notYet;
  clearCloudKey = notYet;
  listAiAccounts = notYet;
  subscribeEvents = notYet;
}
