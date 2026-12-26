import { describe, expect, it, vi } from "vitest";
import type { PermissionGraph, SecurityContract } from "@sentinel/shared-types";
import { INVALID_CONTRACT_NAME, MockTransport } from "../transport/mock";
import { acceptProposal, diffCounts, diffForProposal, generateProposal } from "./proposal";

// Synthetic ID taken from tests/fixtures.
const AGENT = "agt_01J9Z3K8V0XQ7T5R2M4NAGT002";

/** A real proposal from the mock. Pass the same instance the test diffs or accepts against: the mock is stateful. */
async function mockProposal(t: MockTransport): Promise<SecurityContract> {
  const result = await generateProposal(t, { agentId: AGENT, intent: "read docs" });
  if (!result.ok) throw new Error("fixture proposal failed");
  return result.proposal;
}

describe("generateProposal", () => {
  it("empty or whitespace intent short-circuits without calling the transport", async () => {
    const transport = new MockTransport();
    const spy = vi.spyOn(transport, "generateProposedContract");
    for (const intent of ["", "   \n\t"]) {
      const result = await generateProposal(transport, { agentId: AGENT, intent });
      expect(result).toMatchObject({ ok: false, code: "invalid_argument" });
    }
    expect(spy).not.toHaveBeenCalled();
  });

  it("returns a proposed contract with the mock provenance and a trimmed intent", async () => {
    const transport = new MockTransport();
    const spy = vi.spyOn(transport, "generateProposedContract");
    const result = await generateProposal(transport, { agentId: AGENT, intent: "  read docs  " });
    expect(spy).toHaveBeenCalledWith({ agentId: AGENT, intent: "read docs" });
    expect(spy.mock.calls[0][0]).not.toHaveProperty("cloudProvider");
    expect(result.ok).toBe(true);
    if (result.ok) {
      expect(result.proposal).toMatchObject({ status: "proposed", provenance: "mock", intent: "read docs" });
    }
  });

  it("sends consent only when it was given", async () => {
    const transport = new MockTransport();
    const spy = vi.spyOn(transport, "generateProposedContract");
    const req = { agentId: AGENT, intent: "read docs", engine: "claude_code" as const };
    await generateProposal(transport, { ...req, consentToSendIntent: true });
    await generateProposal(transport, { ...req, consentToSendIntent: false });
    expect(spy.mock.calls).toEqual([[{ ...req, consentToSendIntent: true }], [req]]);
  });

  it("passes an explicit engine through", async () => {
    const transport = new MockTransport();
    const spy = vi.spyOn(transport, "generateProposedContract");
    await generateProposal(transport, { agentId: AGENT, intent: "read docs", engine: "template" });
    expect(spy).toHaveBeenCalledWith({ agentId: AGENT, intent: "read docs", engine: "template" });
  });

  it("maps a transport rejection to its envelope code and message", async () => {
    const transport = new MockTransport();
    vi.spyOn(transport, "generateProposedContract").mockRejectedValue({ code: "not_found", message: "agent not found" });
    await expect(generateProposal(transport, { agentId: AGENT, intent: "read docs" })).resolves.toEqual({
      ok: false,
      code: "not_found",
      message: "agent not found",
    });
  });

  it("replaces an unshaped rejection with a generic internal message", async () => {
    const transport = new MockTransport();
    vi.spyOn(transport, "generateProposedContract").mockRejectedValue(new Error("token-SYNTHETIC-123"));
    const result = await generateProposal(transport, { agentId: AGENT, intent: "read docs" });
    expect(result).toEqual({ ok: false, code: "internal", message: "Unexpected error" });
    expect(JSON.stringify(result)).not.toContain("SYNTHETIC");
  });

  it("treats a non-proposed status from the backend as an error", async () => {
    const transport = new MockTransport();
    const proposal = await mockProposal(transport);
    vi.spyOn(transport, "generateProposedContract").mockResolvedValue({ ...proposal, status: "active" });
    await expect(generateProposal(transport, { agentId: AGENT, intent: "read docs" })).resolves.toMatchObject({
      ok: false,
      code: "internal",
    });
  });
});

describe("diffForProposal and diffCounts", () => {
  it("asks the backend for the diff of the proposal and returns its graph", async () => {
    const transport = new MockTransport();
    const proposal = await mockProposal(transport);
    const spy = vi.spyOn(transport, "calculatePermissionDiff");
    const result = await diffForProposal(transport, proposal);
    expect(spy).toHaveBeenCalledWith({ targetContractId: proposal.id });
    expect(result.ok).toBe(true);
    if (result.ok) expect(result.graph.contractId).toEqual(expect.any(String));
  });

  it("forwards an explicit base contract id", async () => {
    const transport = new MockTransport();
    const proposal = await mockProposal(transport);
    const spy = vi.spyOn(transport, "calculatePermissionDiff");
    await diffForProposal(transport, proposal, "ctr_01J9Z3K8V0XQ7T5R2M4NCTR001");
    expect(spy).toHaveBeenCalledWith({
      targetContractId: proposal.id,
      baseContractId: "ctr_01J9Z3K8V0XQ7T5R2M4NCTR001",
    });
  });

  it("a diff error fails closed with the envelope code", async () => {
    const transport = new MockTransport();
    const proposal = await mockProposal(transport);
    vi.spyOn(transport, "calculatePermissionDiff").mockRejectedValue({ code: "not_found", message: "gone" });
    await expect(diffForProposal(transport, proposal)).resolves.toEqual({ ok: false, code: "not_found", message: "gone" });
  });

  it("diffCounts counts edges by their backend change flag", () => {
    const graph = {
      id: "grf_01J9Z3K8V0XQ7T5R2M4NGRF003",
      contractId: "ctr_01J9Z3K8V0XQ7T5R2M4NCTR002",
      baseContractId: "ctr_01J9Z3K8V0XQ7T5R2M4NCTR001",
      nodes: [],
      edges: [
        { from: "action:file_read", to: "resource:/ws/a", effect: "allow", change: "added" },
        { from: "action:file_read", to: "resource:/ws/b", effect: "allow", change: "added" },
        { from: "action:file_read", to: "resource:/ws/c", effect: "allow", change: "removed" },
        { from: "action:file_read", to: "resource:/ws/d", effect: "deny", change: "unchanged" },
      ],
      generatedAt: "2026-12-20T10:03:30Z",
      provenance: "real",
    } satisfies PermissionGraph;
    expect(diffCounts(graph)).toEqual({ added: 2, removed: 1, unchanged: 1 });
    expect(diffCounts({ ...graph, edges: [] })).toEqual({ added: 0, removed: 0, unchanged: 0 });
  });
});

describe("acceptProposal", () => {
  it("refuses a contract that is not a proposal and never validates or creates", async () => {
    const transport = new MockTransport();
    const proposal = await mockProposal(transport);
    const validateSpy = vi.spyOn(transport, "validateContract");
    const createSpy = vi.spyOn(transport, "createContract");
    await expect(acceptProposal(transport, { ...proposal, status: "active" }, true)).resolves.toMatchObject({
      ok: false,
      code: "invalid_argument",
    });
    expect(validateSpy).not.toHaveBeenCalled();
    expect(createSpy).not.toHaveBeenCalled();
  });

  it("validates before creating and creates a labelled mock contract for a valid proposal", async () => {
    const transport = new MockTransport();
    const proposal = await mockProposal(transport);
    const validateSpy = vi.spyOn(transport, "validateContract");
    const createSpy = vi.spyOn(transport, "createContract");
    const result = await acceptProposal(transport, proposal, true);
    expect(validateSpy).toHaveBeenCalledTimes(1);
    expect(createSpy).toHaveBeenCalledTimes(1);
    expect(validateSpy.mock.invocationCallOrder[0]).toBeLessThan(createSpy.mock.invocationCallOrder[0]);
    expect(createSpy.mock.calls[0][0]).toMatchObject({ agentId: AGENT, intent: "read docs", userConfirmed: true });
    expect(result.ok).toBe(true);
    if (result.ok) {
      expect(result.contract).toMatchObject({ status: "active", provenance: "mock", intent: "read docs" });
      expect(result.contract.id).not.toBe(proposal.id);
    }
  });

  it("does not create when validation fails", async () => {
    const transport = new MockTransport();
    const proposal = { ...(await mockProposal(transport)), name: INVALID_CONTRACT_NAME };
    const createSpy = vi.spyOn(transport, "createContract");
    const result = await acceptProposal(transport, proposal, true);
    expect(result).toMatchObject({ ok: false, code: "contract_invalid" });
    expect(createSpy).not.toHaveBeenCalled();
  });

  it("does not create when validation throws", async () => {
    const transport = new MockTransport();
    const proposal = await mockProposal(transport);
    vi.spyOn(transport, "validateContract").mockRejectedValue({ code: "transport_unavailable", message: "down" });
    const createSpy = vi.spyOn(transport, "createContract");
    await expect(acceptProposal(transport, proposal, true)).resolves.toEqual({
      ok: false,
      code: "transport_unavailable",
      message: "down",
    });
    expect(createSpy).not.toHaveBeenCalled();
  });

  it("a malformed proposal gives ok: false and never creates", async () => {
    const transport = new MockTransport();
    const createSpy = vi.spyOn(transport, "createContract");
    const malformed = { ...(await mockProposal(transport)), rules: undefined } as unknown as SecurityContract;
    const result = await acceptProposal(transport, malformed, true);
    expect(result).toEqual({ ok: false, code: "internal", message: "Unexpected error" });
    expect(createSpy).not.toHaveBeenCalled();
  });
});
