import type { ErrorEnvelope, Transport } from "@sentinel/shared-types";

// Replaced by the real Tauri transport once the backend exposes commands (owned by Developer1).
const unavailable = (): Promise<never> =>
  Promise.reject({
    code: "transport_unavailable",
    message: "The backend transport is not available in this build.",
  } satisfies ErrorEnvelope);

export const unavailableTransport: Transport = {
  getAppStatus: unavailable,
  registerAgent: unavailable,
  listAgents: unavailable,
  createContract: unavailable,
  validateContract: unavailable,
  listContracts: unavailable,
  generateProposedContract: unavailable,
  calculatePermissionDiff: unavailable,
  getWorkspace: unavailable,
  setWorkspace: unavailable,
  listSessions: unavailable,
  startSession: unavailable,
  stopSession: unavailable,
  listApprovals: unavailable,
  resolveApproval: unavailable,
  revokePermissions: unavailable,
  getAuditHistory: unavailable,
  exportEvidenceReport: unavailable,
  configureLocalModel: unavailable,
  getLocalModelStatus: unavailable,
  configureCloudModel: unavailable,
  getCloudModelStatus: unavailable,
  clearCloudKey: unavailable,
  listAiAccounts: unavailable,
  runSafetyDrill: unavailable,
  tightenContract: unavailable,
  getOutsideContentLock: unavailable,
  clearOutsideContentLock: unavailable,
  getRuleUsage: unavailable,
  subscribeEvents: unavailable,
};
