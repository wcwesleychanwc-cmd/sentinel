import type {
  CreateContractRequest,
  PolicyRuleInput,
  SecurityContract,
  Transport,
  ValidateContractRequest,
  ValidationError,
} from "@sentinel/shared-types";

/** Local draft state for the contract editor. Framework-free: the UI wraps these functions. */
export type RuleDraft = PolicyRuleInput & { key: string };
export type ContractDraft = { agentId: string; name: string; intent: string; rules: RuleDraft[] };
export type FieldErrors = { form: string[]; byKey: Record<string, string[]>; byField: Record<string, string[]> };
export type SubmitResult = { ok: true; contract: SecurityContract } | { ok: false; code: string; message: string; view?: FieldErrors };

// Keys are module-local and never sent to the backend. The counter keeps them unique across drafts.
let keyCounter = 0;
const nextKey = (): string => `r${++keyCounter}`;

export function emptyDraft(agentId: string): ContractDraft {
  return { agentId, name: "", intent: "", rules: [] };
}

/** Only the fields a rule input has, each with a fresh key. */
export const toDrafts = (rules: PolicyRuleInput[]): RuleDraft[] =>
  rules.map((r) => ({
    key: nextKey(),
    effect: r.effect,
    actionKind: r.actionKind,
    resource: r.resource,
    ...(r.description === undefined ? {} : { description: r.description }),
    enabled: r.enabled,
  }));

/** Starts an "edit as new contract" draft. Backend ids are dropped; the new contract gets its own. */
export function draftFromContract(c: SecurityContract): ContractDraft {
  return {
    agentId: c.agentId,
    name: c.name,
    intent: c.intent ?? "",
    rules: toDrafts(c.rules),
  };
}

/** New rules default to deny, so an unfinished rule never grants access. */
export function newRule(): RuleDraft {
  return { key: nextKey(), effect: "deny", actionKind: "file_read", resource: "", enabled: true };
}

export function addRule(d: ContractDraft): ContractDraft {
  return { ...d, rules: [...d.rules, newRule()] };
}

export function updateRule(d: ContractDraft, key: string, patch: Partial<PolicyRuleInput>): ContractDraft {
  return { ...d, rules: d.rules.map((r) => (r.key === key ? { ...r, ...patch, key: r.key } : r)) };
}

export function removeRule(d: ContractDraft, key: string): ContractDraft {
  return { ...d, rules: d.rules.filter((r) => r.key !== key) };
}

/** Strips the local key and omits an empty description, so the request matches PolicyRuleInput exactly. */
const toInput = (r: RuleDraft): PolicyRuleInput => ({
  effect: r.effect,
  actionKind: r.actionKind,
  resource: r.resource,
  ...(r.description ? { description: r.description } : {}),
  enabled: r.enabled,
});

export function toValidateRequest(d: ContractDraft): ValidateContractRequest {
  return { agentId: d.agentId, name: d.name, rules: d.rules.map(toInput) };
}

/** The literal `true` type means callers must pass an explicit confirm, never a variable boolean. */
export function toCreateRequest(d: ContractDraft, confirmed: true): CreateContractRequest {
  return {
    agentId: d.agentId,
    name: d.name,
    rules: d.rules.map(toInput),
    ...(d.intent ? { intent: d.intent } : {}),
    userConfirmed: confirmed,
  };
}

const RULE_PATH = /^rules\[(\d+)\](?:\.[A-Za-z]+)?$/;
const TOP_LEVEL_PATH = /^[A-Za-z]+$/;

/**
 * Maps backend validation paths onto the draft. The backend emits `rules[N].<field>` (N is the index in the
 * request, so it is mapped to that rule's key), a bare top-level field such as `name` or `agentId`, or a bare
 * `rules` for the count limit. Unknown rule indexes and any other path go to `form`.
 */
export function errorsByField(d: ContractDraft, errors: ValidationError[]): FieldErrors {
  const view: FieldErrors = { form: [], byKey: {}, byField: {} };
  const add = (bucket: Record<string, string[]>, id: string, message: string): void => {
    (bucket[id] ??= []).push(message);
  };
  for (const { path, message } of errors) {
    const rule = RULE_PATH.exec(path);
    if (rule !== null) {
      const target = d.rules[Number(rule[1])];
      if (target === undefined) view.form.push(message);
      else add(view.byKey, target.key, message);
    } else if (TOP_LEVEL_PATH.test(path)) {
      add(view.byField, path, message);
    } else {
      view.form.push(message);
    }
  }
  return view;
}

/** Returns code and message only when the value has that shape. Anything else gets a generic message, never its contents. */
export function envelopeMessage(e: unknown): { code: string; message: string } {
  if (typeof e === "object" && e !== null) {
    const { code, message } = e as { code?: unknown; message?: unknown };
    if (typeof code === "string" && typeof message === "string") return { code, message };
  }
  return { code: "internal", message: "Unexpected error" };
}

/** Live validation. A transport error is never "valid" (fail closed). */
export async function validateDraft(
  t: Transport,
  d: ContractDraft,
): Promise<{ valid: boolean; view: FieldErrors; code?: string }> {
  try {
    const res = await t.validateContract(toValidateRequest(d));
    return { valid: res.valid === true && res.errors.length === 0, view: errorsByField(d, res.errors) };
  } catch (e) {
    const { code, message } = envelopeMessage(e);
    return { valid: false, code, view: { form: [message], byKey: {}, byField: {} } };
  }
}

/** Validates first and calls createContract only if validation passes. Any failure returns ok: false. */
export async function submitDraft(t: Transport, d: ContractDraft, confirmed: true): Promise<SubmitResult> {
  try {
    const check = await t.validateContract(toValidateRequest(d));
    if (check.valid !== true || check.errors.length > 0) {
      return {
        ok: false,
        code: "contract_invalid",
        message: "The contract failed validation.",
        view: errorsByField(d, check.errors),
      };
    }
  } catch (e) {
    return { ok: false, ...envelopeMessage(e) };
  }
  try {
    const contract = await t.createContract(toCreateRequest(d, confirmed));
    return { ok: true, contract };
  } catch (e) {
    return { ok: false, ...envelopeMessage(e) };
  }
}
