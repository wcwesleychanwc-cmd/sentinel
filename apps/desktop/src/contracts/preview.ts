// Dev-only preview of editor.ts against MockTransport (served by `vite`, not part of `vite build`).
// shortcut: plain DOM for screenshots only; Developer 2 replaces it with the React editor (P2-D2-01 UI).
import type { ActionKind, Effect } from "@sentinel/shared-types";
import { MockTransport, INVALID_CONTRACT_NAME } from "../transport/mock";
import {
  type ContractDraft,
  type FieldErrors,
  addRule,
  emptyDraft,
  removeRule,
  submitDraft,
  updateRule,
  validateDraft,
} from "./editor";

const EFFECTS: Effect[] = ["deny", "require_approval", "allow"];
const KINDS: ActionKind[] = ["file_read", "file_write", "file_delete", "shell_exec", "network_connect", "mcp_call", "secret_access"];

const t = new MockTransport();
const agent = (await t.listAgents())[0];
let draft: ContractDraft = addRule(emptyDraft(agent?.id ?? "agt_missing"));
let errors: FieldErrors = { form: [], byKey: {}, byField: {} };
let result = "";
const app = document.getElementById("app")!;

function el<K extends keyof HTMLElementTagNameMap>(tag: K, props: Record<string, unknown> = {}, ...kids: (Node | string)[]): HTMLElementTagNameMap[K] {
  const n: HTMLElementTagNameMap[K] = document.createElement(tag);
  Object.assign(n, props);
  n.append(...kids);
  return n;
}
const errs = (list: string[] = [], id?: string) => list.map((m) => el("p", { className: "err", id: id ?? "" }, m));
const select = <T extends string>(label: string, opts: T[], value: T, on: (v: T) => void) => {
  const s = el("select", { ariaLabel: label });
  s.append(...opts.map((o) => el("option", { value: o, selected: o === value }, o)));
  s.onchange = () => on(s.value as T);
  return s;
};

function render(): void {
  const name = el("input", { type: "text", id: "name", value: draft.name });
  name.oninput = () => (draft = { ...draft, name: name.value });
  const intent = el("textarea", { id: "intent", rows: 2, value: draft.intent });
  intent.oninput = () => (draft = { ...draft, intent: intent.value });

  const rows = draft.rules.map((r, i) => {
    const res = el("input", { type: "text", value: r.resource, ariaLabel: `Rule ${i + 1} resource` });
    res.oninput = () => (draft = updateRule(draft, r.key, { resource: res.value }));
    const enabled = el("input", { type: "checkbox", checked: r.enabled, ariaLabel: `Rule ${i + 1} enabled` });
    enabled.onchange = () => (draft = updateRule(draft, r.key, { enabled: enabled.checked }));
    const del = el("button", { type: "button", onclick: () => ((draft = removeRule(draft, r.key)), render()) }, "Remove");
    return el(
      "tr",
      {},
      el("td", {}, select(`Rule ${i + 1} effect`, EFFECTS, r.effect, (v) => (draft = updateRule(draft, r.key, { effect: v })))),
      el("td", {}, select(`Rule ${i + 1} action`, KINDS, r.actionKind, (v) => (draft = updateRule(draft, r.key, { actionKind: v })))),
      el("td", {}, res, ...errs(errors.byKey[r.key])),
      el("td", {}, enabled),
      el("td", {}, del),
    );
  });

  const confirm = el("input", { type: "checkbox", id: "confirm" });
  app.replaceChildren(
    el("p", {}, `Agent: ${draft.agentId}. Default effect: deny. Name "${INVALID_CONTRACT_NAME}" triggers the mock's validation error.`),
    el("label", { htmlFor: "name" }, "Contract name"), name, ...errs(errors.byField.name),
    el("label", { htmlFor: "intent" }, "Intent (optional)"), intent,
    el("h2", {}, "Rules"),
    el("table", {}, el("thead", {}, el("tr", {}, ...["Effect", "Action", "Resource", "Enabled", ""].map((h) => el("th", {}, h)))), el("tbody", {}, ...rows)),
    el("button", { type: "button", onclick: () => ((draft = addRule(draft)), render()) }, "Add rule (defaults to deny)"),
    ...errs(errors.form),
    el("div", {}, el("button", { type: "button", onclick: async () => { const v = await validateDraft(t, draft); errors = v.view; result = v.valid ? "Backend (mock) says: valid." : "Backend (mock) says: invalid."; render(); } }, "Validate")),
    el("label", {}, confirm, " I have reviewed these rules and confirm creating this contract"),
    el("button", { type: "button", onclick: async () => {
      if (!confirm.checked) { result = "Not created: tick the confirmation first."; return render(); }
      const r = await submitDraft(t, draft, true);
      // A create attempt supersedes earlier validation messages.
      errors = r.ok ? { form: [], byKey: {}, byField: {} } : { form: [`${r.code}: ${r.message}`], byKey: {}, byField: {} };
      result = r.ok ? `Created ${r.contract.id} (status ${r.contract.status}, provenance ${r.contract.provenance}).` : `Not created: ${r.code}: ${r.message}`;
      render();
    } }, "Create contract"),
    el("p", { id: "result", role: "status" }, result),
  );
}
render();
