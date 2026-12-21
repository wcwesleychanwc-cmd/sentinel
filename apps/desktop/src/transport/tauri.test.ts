import { beforeEach, describe, expect, it, vi } from "vitest";
import type { ApprovalRequest, Transport } from "@sentinel/shared-types";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

import { TauriTransport } from "./tauri";

const approval: ApprovalRequest = {
  id: "apr_1",
  actionId: "act_1",
  sessionId: "ses_1",
  summary: "synthetic",
  status: "pending",
  requestedAt: "2026-12-20T00:00:00Z",
  expiresAt: "2026-12-20T00:02:00Z",
  provenance: "simulated",
};

beforeEach(() => invoke.mockReset());

describe("TauriTransport", () => {
  it("getAppStatus calls get_app_status and returns the value", async () => {
    invoke.mockResolvedValue({ backendVersion: "x" });
    await expect(new TauriTransport().getAppStatus({})).resolves.toEqual({ backendVersion: "x" });
    expect(invoke).toHaveBeenCalledWith("get_app_status", undefined);
  });

  it("listApprovals passes the request object under `request`", async () => {
    invoke.mockResolvedValue([approval]);
    await expect(new TauriTransport().listApprovals({ status: "pending" })).resolves.toEqual([approval]);
    expect(invoke).toHaveBeenCalledWith("list_approvals", { request: { status: "pending" } });
  });

  it("resolveApproval passes approvalId and resolution unchanged", async () => {
    invoke.mockResolvedValue({ ...approval, status: "approved" });
    const done = await new TauriTransport().resolveApproval({ approvalId: "apr_1", resolution: "approve" });
    expect(done.status).toBe("approved");
    expect(invoke).toHaveBeenCalledWith("resolve_approval", {
      request: { approvalId: "apr_1", resolution: "approve" },
    });
  });

  it("getAuditHistory and exportEvidenceReport pass the request under `request`", async () => {
    invoke.mockResolvedValueOnce({ items: [], nextCursor: null });
    const req = { sessionId: "ses_1", limit: 10 };
    await expect(new TauriTransport().getAuditHistory(req)).resolves.toEqual({ items: [], nextCursor: null });
    expect(invoke).toHaveBeenCalledWith("get_audit_history", { request: req });
    invoke.mockResolvedValueOnce({ id: "rpt_1", redacted: true });
    await new TauriTransport().exportEvidenceReport({ format: "markdown" });
    expect(invoke).toHaveBeenCalledWith("export_evidence_report", { request: { format: "markdown" } });
    invoke.mockRejectedValueOnce({ code: "not_found", message: "Session not found." });
    const error = await new TauriTransport().exportEvidenceReport({ format: "json", sessionIds: ["x"] }).catch((e: unknown) => e);
    expect(error).toEqual({ code: "not_found", message: "Session not found." });
  });

  it("listContracts and revokePermissions pass the request under `request` and keep backend errors", async () => {
    invoke.mockResolvedValueOnce([]);
    await expect(new TauriTransport().listContracts({ status: "active" })).resolves.toEqual([]);
    expect(invoke).toHaveBeenCalledWith("list_contracts", { request: { status: "active" } });
    invoke.mockResolvedValueOnce({ contract: { id: "ctr_1" }, revokedRuleIds: ["rul_1"] });
    const req = { contractId: "ctr_1", ruleIds: ["rul_1"] };
    await expect(new TauriTransport().revokePermissions(req)).resolves.toEqual({
      contract: { id: "ctr_1" },
      revokedRuleIds: ["rul_1"],
    });
    expect(invoke).toHaveBeenCalledWith("revoke_permissions", { request: req });
    invoke.mockRejectedValueOnce({ code: "invalid_argument", message: "Invalid request." });
    const error = await new TauriTransport().revokePermissions({ contractId: "ctr_1" }).catch((e: unknown) => e);
    expect(error).toEqual({ code: "invalid_argument", message: "Invalid request." });
  });

  it("every other operation rejects transport_unavailable without calling the backend", async () => {
    const transport = new TauriTransport();
    const real = [
      "getAppStatus",
      "listApprovals",
      "resolveApproval",
      "getAuditHistory",
      "exportEvidenceReport",
      "listContracts",
      "revokePermissions",
    ];
    const names = (Object.getOwnPropertyNames(transport) as (keyof Transport)[]).filter(
      (n) => !real.includes(n),
    );
    expect(names).toHaveLength(14);
    for (const name of names) {
      const method = transport[name] as unknown as (...args: unknown[]) => Promise<unknown>;
      const error = await method({}, () => {}).catch((e: unknown) => e);
      expect(error).toEqual({ code: "transport_unavailable", message: "Not available in this build yet." });
    }
    expect(invoke).not.toHaveBeenCalled();
  });

  it("keeps a backend ErrorEnvelope", async () => {
    invoke.mockRejectedValueOnce({ code: "approval_expired", message: "Approval has expired." });
    const error = await new TauriTransport()
      .resolveApproval({ approvalId: "a", resolution: "deny" })
      .catch((e: unknown) => e);
    expect(error).toEqual({ code: "approval_expired", message: "Approval has expired." });
  });

  it("turns anything else into a generic internal error and never echoes it", async () => {
    for (const raw of ["command not allowed: SECRET", new Error("SECRET"), { code: "weird", message: "SECRET" }, null, 42]) {
      invoke.mockRejectedValueOnce(raw);
      const error = await new TauriTransport().listApprovals({}).catch((e: unknown) => e);
      expect(error).toEqual({ code: "internal", message: "Unexpected error" });
    }
  });
});
