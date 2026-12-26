import { describe, expect, it, vi } from "vitest";
import type { SecurityContract } from "@sentinel/shared-types";
import { INVALID_CONTRACT_NAME, MockTransport } from "../transport/mock";
import {
  addRule,
  draftFromContract,
  emptyDraft,
  envelopeMessage,
  errorsByField,
  newRule,
  removeRule,
  submitDraft,
  toCreateRequest,
  toValidateRequest,
  updateRule,
  validateDraft,
} from "./editor";

// Synthetic ID taken from tests/fixtures.
const AGENT = "agt_01J9Z3K8V0XQ7T5R2M4NAGT002";
const GOOD_RULE = { effect: "allow", actionKind: "file_read", resource: "/ws/docs/**", enabled: true } as const;

describe("contract editor defaults", () => {
  it("newRule defaults to a deny rule that is enabled and empty", () => {
    const rule = newRule();
    expect(rule).toMatchObject({ effect: "deny", actionKind: "file_read", resource: "", enabled: true });
    expect(rule.key).toEqual(expect.any(String));
  });

  it("emptyDraft has no rules", () => {
    expect(emptyDraft(AGENT)).toEqual({ agentId: AGENT, name: "", intent: "", rules: [] });
  });
});

describe("draft updates", () => {
  it("add, update and remove are immutable and keys are unique", () => {
    const d0 = emptyDraft(AGENT);
    const d1 = addRule(d0);
    const d2 = addRule(d1);
    expect(d0.rules).toHaveLength(0);
    expect(d1.rules).toHaveLength(1);
    expect(d2.rules).toHaveLength(2);
    const [first, second] = d2.rules;
    expect(first.key).not.toBe(second.key);

    const d3 = updateRule(d2, first.key, { resource: "/ws/x", effect: "allow" });
    expect(d2.rules[0]).toMatchObject({ resource: "", effect: "deny" });
    expect(d3.rules[0]).toMatchObject({ key: first.key, resource: "/ws/x", effect: "allow" });

    const d4 = removeRule(d3, first.key);
    expect(d4.rules.map((r) => r.key)).toEqual([second.key]);
    expect(d3.rules).toHaveLength(2);
  });
});

describe("request builders", () => {
  it("toCreateRequest strips keys, omits empty intent and description, and sets userConfirmed", () => {
    const d = addRule({ ...emptyDraft(AGENT), name: "Synthetic" });
    const req = toCreateRequest(d, true);
    expect(req).toEqual({
      agentId: AGENT,
      name: "Synthetic",
      rules: [{ effect: "deny", actionKind: "file_read", resource: "", enabled: true }],
      userConfirmed: true,
    });
    expect(req).not.toHaveProperty("intent");
    expect(req.rules[0]).not.toHaveProperty("key");
    expect(req.rules[0]).not.toHaveProperty("description");
  });

  it("toCreateRequest keeps a non-empty intent and description", () => {
    const d = addRule({ ...emptyDraft(AGENT), name: "n", intent: "read docs" });
    const req = toCreateRequest(updateRule(d, d.rules[0].key, { description: "why" }), true);
    expect(req.intent).toBe("read docs");
    expect(req.rules[0].description).toBe("why");
  });

  it("toValidateRequest has no userConfirmed and no keys", () => {
    const req = toValidateRequest(addRule({ ...emptyDraft(AGENT), name: "n" }));
    expect(req).not.toHaveProperty("userConfirmed");
    expect(req).not.toHaveProperty("intent");
    expect(req.rules[0]).not.toHaveProperty("key");
  });
});

describe("draftFromContract", () => {
  it("copies name, intent and rules, and drops backend ids", async () => {
    const transport = new MockTransport();
    const withRule = addRule({ ...emptyDraft(AGENT), name: "Synthetic", intent: "read docs" });
    const created = await transport.createContract(
      toCreateRequest(updateRule(withRule, withRule.rules[0].key, GOOD_RULE), true),
    );
    const copy = draftFromContract(created);
    expect(copy).toMatchObject({ agentId: AGENT, name: "Synthetic", intent: "read docs" });
    expect(copy).not.toHaveProperty("id");
    expect(copy.rules[0]).not.toHaveProperty("id");
    expect(copy.rules[0]).not.toHaveProperty("contractId");
    expect(copy.rules[0].key).toEqual(expect.any(String));
  });

  it("an intent-less contract gives an empty intent", () => {
    const contract = { agentId: AGENT, name: "n", rules: [], intent: undefined } as unknown as SecurityContract;
    expect(draftFromContract(contract).intent).toBe("");
  });
});

describe("errorsByField", () => {
  const d = addRule(addRule(emptyDraft(AGENT)));
  const [first, second] = d.rules;

  it("maps rules[N].field to the Nth rule's key", () => {
    const view = errorsByField(d, [{ path: "rules[1].resource", code: "contract_invalid", message: "bad resource" }]);
    expect(view.byKey).toEqual({ [second.key]: ["bad resource"] });
    expect(view.byKey[first.key]).toBeUndefined();
    expect(view.form).toEqual([]);
  });

  it("maps top-level fields to byField", () => {
    const view = errorsByField(d, [{ path: "name", code: "contract_invalid", message: "bad name" }]);
    expect(view.byField).toEqual({ name: ["bad name"] });
    expect(view.form).toEqual([]);
  });

  it("sends an unknown rule index to form", () => {
    const view = errorsByField(d, [{ path: "rules[9].x", code: "contract_invalid", message: "gone" }]);
    expect(view.form).toEqual(["gone"]);
    expect(view.byKey).toEqual({});
  });

  it("sends a garbage path to form", () => {
    const view = errorsByField(d, [{ path: "rules[0", code: "contract_invalid", message: "odd" }]);
    expect(view.form).toEqual(["odd"]);
    expect(view.byField).toEqual({});
  });
});

describe("envelopeMessage", () => {
  it("returns code and message from an ErrorEnvelope-shaped object", () => {
    expect(envelopeMessage({ code: "conflict", message: "already there", details: { x: 1 } })).toEqual({
      code: "conflict",
      message: "already there",
    });
  });

  it("returns a generic message for Error, string and null, without the input text", () => {
    const generic = { code: "internal", message: "Unexpected error" };
    const secret = "token-SYNTHETIC-123";
    for (const input of [new Error(secret), secret, null, { secret }]) {
      const result = envelopeMessage(input);
      expect(result).toEqual(generic);
      expect(JSON.stringify(result)).not.toContain("SYNTHETIC");
    }
  });
});

describe("validateDraft", () => {
  it("reports valid for a passing draft", async () => {
    const d = { ...emptyDraft(AGENT), name: "Synthetic" };
    await expect(validateDraft(new MockTransport(), d)).resolves.toEqual({
      valid: true,
      view: { form: [], byKey: {}, byField: {} },
    });
  });

  it("fails closed with a form message when the transport throws", async () => {
    const transport = new MockTransport();
    vi.spyOn(transport, "validateContract").mockRejectedValue({ code: "transport_unavailable", message: "down" });
    const result = await validateDraft(transport, { ...emptyDraft(AGENT), name: "Synthetic" });
    expect(result.valid).toBe(false);
    expect(result.code).toBe("transport_unavailable");
    expect(result.view.form).toEqual(["down"]);
  });
});

describe("submitDraft", () => {
  it("does not create when the backend rejects the name", async () => {
    const transport = new MockTransport();
    const createSpy = vi.spyOn(transport, "createContract");
    const d = { ...emptyDraft(AGENT), name: INVALID_CONTRACT_NAME };
    const result = await submitDraft(transport, d, true);
    expect(result).toMatchObject({ ok: false, code: "contract_invalid", message: "The contract failed validation." });
    // The per-field errors survive, matching what validateDraft shows for the same draft.
    if (!result.ok) expect(result.view).toEqual((await validateDraft(transport, d)).view);
    if (!result.ok) expect(result.view?.byField.name?.length).toBeGreaterThan(0);
    expect(createSpy).not.toHaveBeenCalled();
  });

  it("does not create when validation throws", async () => {
    const transport = new MockTransport();
    vi.spyOn(transport, "validateContract").mockRejectedValue({ code: "transport_unavailable", message: "down" });
    const createSpy = vi.spyOn(transport, "createContract");
    await expect(submitDraft(transport, { ...emptyDraft(AGENT), name: "Synthetic" }, true)).resolves.toEqual({
      ok: false,
      code: "transport_unavailable",
      message: "down",
    });
    expect(createSpy).not.toHaveBeenCalled();
  });

  it("creates a labelled mock contract for a valid draft", async () => {
    const transport = new MockTransport();
    const createSpy = vi.spyOn(transport, "createContract");
    const d = addRule({ ...emptyDraft(AGENT), name: "Synthetic" });
    const result = await submitDraft(transport, d, true);
    expect(createSpy).toHaveBeenCalledWith(toCreateRequest(d, true));
    expect(result.ok).toBe(true);
    if (result.ok) expect(result.contract).toMatchObject({ name: "Synthetic", status: "active", provenance: "mock" });
  });

  it("maps a createContract error to ok: false", async () => {
    const transport = new MockTransport();
    vi.spyOn(transport, "createContract").mockRejectedValue({ code: "not_found", message: "agent not found" });
    await expect(submitDraft(transport, { ...emptyDraft(AGENT), name: "n" }, true)).resolves.toEqual({
      ok: false,
      code: "not_found",
      message: "agent not found",
    });
  });
});
