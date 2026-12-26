import type {
  Change,
  CloudProvider,
  PermissionGraph,
  ProposalSource,
  SecurityContract,
  Transport,
} from "@sentinel/shared-types";
import { draftFromContract, envelopeMessage, submitDraft } from "./editor";
import type { SubmitResult } from "./editor";

/**
 * Proposal review logic. The backend generates proposals and computes permission diffs. The UI shows them and
 * applies one only after an explicit confirm. Framework-free: the UI wraps these functions.
 */
export type ProposalRequest = {
  agentId: string;
  intent: string;
  engine?: ProposalSource;
  /** Only with the `cloud_model` engine. */
  cloudProvider?: CloudProvider;
  consentToSendIntent?: boolean;
};
export type ProposalResult = { ok: true; proposal: SecurityContract } | { ok: false; code: string; message: string };
export type DiffResult = { ok: true; graph: PermissionGraph } | { ok: false; code: string; message: string };

/** Asks the backend for a proposal. */
export async function generateProposal(t: Transport, req: ProposalRequest): Promise<ProposalResult> {
  const intent = req.intent.trim();
  if (intent === "") {
    return { ok: false, code: "invalid_argument", message: "Describe what the agent should be allowed to do." };
  }
  try {
    const proposal = await t.generateProposedContract({
      agentId: req.agentId,
      intent,
      ...(req.engine === undefined ? {} : { engine: req.engine }),
      ...(req.cloudProvider === undefined ? {} : { cloudProvider: req.cloudProvider }),
      ...(req.consentToSendIntent === true ? { consentToSendIntent: true } : {}),
    });
    // A proposal is never active. Any other status from the backend is a failure, not a proposal.
    if (proposal.status !== "proposed") {
      return { ok: false, code: "internal", message: "The backend returned an unexpected contract." };
    }
    return { ok: true, proposal };
  } catch (e) {
    return { ok: false, ...envelopeMessage(e) };
  }
}

/** Asks the backend for the diff between a base contract (optional) and the proposal. The UI never recomputes it. */
export async function diffForProposal(
  t: Transport,
  proposal: SecurityContract,
  baseContractId?: string,
): Promise<DiffResult> {
  try {
    const graph = await t.calculatePermissionDiff({
      targetContractId: proposal.id,
      ...(baseContractId === undefined ? {} : { baseContractId }),
    });
    return { ok: true, graph };
  } catch (e) {
    return { ok: false, ...envelopeMessage(e) };
  }
}

/** Counts edges by their backend `change` flag for display. No exposure logic: the backend decided what changed. */
export function diffCounts(graph: PermissionGraph): Record<Change, number> {
  const counts: Record<Change, number> = { added: 0, removed: 0, unchanged: 0 };
  for (const edge of graph.edges) counts[edge.change] += 1;
  return counts;
}

/**
 * Creates a contract from the proposal, through the editor's validate-then-create path. The literal `true` type
 * means callers must pass an explicit confirm, never a variable boolean.
 */
export async function acceptProposal(
  t: Transport,
  proposal: SecurityContract,
  confirmed: true,
): Promise<SubmitResult> {
  // Only a proposal can be accepted here; anything else is never re-created as a new active contract.
  if (proposal.status !== "proposed") return { ok: false, code: "invalid_argument", message: "Only a proposed contract can be accepted." };
  try {
    return await submitDraft(t, draftFromContract(proposal), confirmed);
  } catch (e) {
    return { ok: false, ...envelopeMessage(e) };
  }
}
