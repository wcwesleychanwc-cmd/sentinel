import type { Agent } from "./generated/Agent";
import type { AiAccountStatus } from "./generated/AiAccountStatus";
import type { AppStatus } from "./generated/AppStatus";
import type { ApprovalRequest } from "./generated/ApprovalRequest";
import type { CalculatePermissionDiffRequest } from "./generated/CalculatePermissionDiffRequest";
import type { ClearCloudKeyRequest } from "./generated/ClearCloudKeyRequest";
import type { ClearOutsideContentLockRequest } from "./generated/ClearOutsideContentLockRequest";
import type { CloudModelStatus } from "./generated/CloudModelStatus";
import type { ConfigureCloudModelRequest } from "./generated/ConfigureCloudModelRequest";
import type { ConfigureLocalModelRequest } from "./generated/ConfigureLocalModelRequest";
import type { CreateContractRequest } from "./generated/CreateContractRequest";
import type { DrillReport } from "./generated/DrillReport";
import type { EventEnvelope } from "./generated/EventEnvelope";
import type { EvidenceReport } from "./generated/EvidenceReport";
import type { ExportEvidenceReportRequest } from "./generated/ExportEvidenceReportRequest";
import type { GenerateProposedContractRequest } from "./generated/GenerateProposedContractRequest";
import type { GetAppStatusRequest } from "./generated/GetAppStatusRequest";
import type { GetAuditHistoryRequest } from "./generated/GetAuditHistoryRequest";
import type { GetAuditHistoryResponse } from "./generated/GetAuditHistoryResponse";
import type { GetCloudModelStatusRequest } from "./generated/GetCloudModelStatusRequest";
import type { GetLocalModelStatusRequest } from "./generated/GetLocalModelStatusRequest";
import type { GetOutsideContentLockRequest } from "./generated/GetOutsideContentLockRequest";
import type { GetRuleUsageRequest } from "./generated/GetRuleUsageRequest";
import type { GetWorkspaceRequest } from "./generated/GetWorkspaceRequest";
import type { ListAgentsRequest } from "./generated/ListAgentsRequest";
import type { ListAiAccountsRequest } from "./generated/ListAiAccountsRequest";
import type { ListApprovalsRequest } from "./generated/ListApprovalsRequest";
import type { ListContractsRequest } from "./generated/ListContractsRequest";
import type { ListSessionsRequest } from "./generated/ListSessionsRequest";
import type { LocalModelStatus } from "./generated/LocalModelStatus";
import type { OutsideContentLock } from "./generated/OutsideContentLock";
import type { PermissionGraph } from "./generated/PermissionGraph";
import type { ProtectedSession } from "./generated/ProtectedSession";
import type { RegisterAgentRequest } from "./generated/RegisterAgentRequest";
import type { ResolveApprovalRequest } from "./generated/ResolveApprovalRequest";
import type { RevokePermissionsRequest } from "./generated/RevokePermissionsRequest";
import type { RevokePermissionsResponse } from "./generated/RevokePermissionsResponse";
import type { RuleUsage } from "./generated/RuleUsage";
import type { RunSafetyDrillRequest } from "./generated/RunSafetyDrillRequest";
import type { SecurityContract } from "./generated/SecurityContract";
import type { SetWorkspaceRequest } from "./generated/SetWorkspaceRequest";
import type { StartSessionRequest } from "./generated/StartSessionRequest";
import type { StopSessionRequest } from "./generated/StopSessionRequest";
import type { SubscribeEventsRequest } from "./generated/SubscribeEventsRequest";
import type { TightenContractRequest } from "./generated/TightenContractRequest";
import type { TightenContractResponse } from "./generated/TightenContractResponse";
import type { ValidateContractRequest } from "./generated/ValidateContractRequest";
import type { ValidateContractResponse } from "./generated/ValidateContractResponse";
import type { WorkspaceStatus } from "./generated/WorkspaceStatus";

/**
 * Frontend access to the Rust backend: one method per operation in INTERFACES.md.
 *
 * Errors reject with an ErrorEnvelope. The UI never decides authorization: it renders
 * the backend's decisions and never recomputes exposure or enforcement verification.
 */
export interface Transport {
  getAppStatus(req: GetAppStatusRequest): Promise<AppStatus>;
  registerAgent(req: RegisterAgentRequest): Promise<Agent>;
  listAgents(req: ListAgentsRequest): Promise<Agent[]>;
  createContract(req: CreateContractRequest): Promise<SecurityContract>;
  validateContract(req: ValidateContractRequest): Promise<ValidateContractResponse>;
  listContracts(req: ListContractsRequest): Promise<SecurityContract[]>;
  generateProposedContract(req: GenerateProposedContractRequest): Promise<SecurityContract>;
  calculatePermissionDiff(req: CalculatePermissionDiffRequest): Promise<PermissionGraph>;
  /** The folder the agent works in. Changing it starts over with a contract that allows nothing. */
  getWorkspace(req: GetWorkspaceRequest): Promise<WorkspaceStatus>;
  setWorkspace(req: SetWorkspaceRequest): Promise<WorkspaceStatus>;
  /** Newest first. The first one is the current session. */
  listSessions(req: ListSessionsRequest): Promise<ProtectedSession[]>;
  startSession(req: StartSessionRequest): Promise<ProtectedSession>;
  stopSession(req: StopSessionRequest): Promise<ProtectedSession>;
  listApprovals(req: ListApprovalsRequest): Promise<ApprovalRequest[]>;
  resolveApproval(req: ResolveApprovalRequest): Promise<ApprovalRequest>;
  revokePermissions(req: RevokePermissionsRequest): Promise<RevokePermissionsResponse>;
  getAuditHistory(req: GetAuditHistoryRequest): Promise<GetAuditHistoryResponse>;
  exportEvidenceReport(req: ExportEvidenceReportRequest): Promise<EvidenceReport>;
  configureLocalModel(req: ConfigureLocalModelRequest): Promise<LocalModelStatus>;
  getLocalModelStatus(req: GetLocalModelStatusRequest): Promise<LocalModelStatus>;
  /** apiKey is write-only: the backend stores it in the OS keychain and never returns it. */
  configureCloudModel(req: ConfigureCloudModelRequest): Promise<CloudModelStatus>;
  getCloudModelStatus(req: GetCloudModelStatusRequest): Promise<CloudModelStatus[]>;
  clearCloudKey(req: ClearCloudKeyRequest): Promise<CloudModelStatus>;
  /** Which of the user's own AI tools can draft contracts. Carries no account details. */
  listAiAccounts(req: ListAiAccountsRequest): Promise<AiAccountStatus[]>;
  /** Judges a fixed attack list against the current contract. Nothing is executed or recorded. */
  runSafetyDrill(req: RunSafetyDrillRequest): Promise<DrillReport>;
  /** Adds the backend's own deny rules for the named attacks. It can only narrow the contract. */
  tightenContract(req: TightenContractRequest): Promise<TightenContractResponse>;
  getOutsideContentLock(req: GetOutsideContentLockRequest): Promise<OutsideContentLock>;
  clearOutsideContentLock(req: ClearOutsideContentLockRequest): Promise<OutsideContentLock>;
  getRuleUsage(req: GetRuleUsageRequest): Promise<RuleUsage>;
  /** Resolves to an unsubscribe function. Closing the stream is unsubscribing. */
  subscribeEvents(
    req: SubscribeEventsRequest,
    onEvent: (event: EventEnvelope) => void,
  ): Promise<() => void>;
}
