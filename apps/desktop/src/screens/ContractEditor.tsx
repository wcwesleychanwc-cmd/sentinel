import { useEffect, useId, useRef, useState } from "react";
import type {
  ActionKind,
  Agent,
  Effect,
  PolicyRuleInput,
  SecurityContract,
  Transport,
} from "@sentinel/shared-types";
import { ConfirmControl } from "../components/ConfirmControl";
import { errorLine } from "../components/errorLine";
import { EXACT_TEXT } from "../components/exactText";
import { plural } from "../components/plural";
import { ProfilePicker } from "../components/ProfilePicker";
import { RuleLine } from "../components/RuleLine";
import { useReturnFocus } from "../components/useReturnFocus";
import {
  addRule,
  emptyDraft,
  removeRule,
  submitDraft,
  toDrafts,
  updateRule,
  validateDraft,
  type ContractDraft,
  type FieldErrors,
  type RuleDraft,
} from "../contracts/editor";
import { REPLACE_CONSEQUENCE } from "../contracts/consequence";
import { deleteProfile, fillFolder, loadProfiles, saveProfile, type Profile } from "../contracts/profiles";

const EFFECTS: Effect[] = ["allow", "deny", "require_approval"];
const ACTION_KINDS: ActionKind[] = [
  "file_read",
  "file_write",
  "file_delete",
  "shell_exec",
  "network_connect",
  "mcp_call",
  "secret_access",
];
const RULES_NOTE = "Anything no rule allows is denied. The backend checks every rule; this screen does not.";
const RESOURCE_NOTE = "Resource examples: /ws/src/** for files, git for a command, api.example.com:443 for a site.";
const INTENT_HINT = "Used to explain the contract. Never logged.";
const CREATE_CONSEQUENCE = `${REPLACE_CONSEQUENCE} Check every rule first.`;
// Shown when the backend says "invalid" without saying where, so a rejection never looks like a pass.
const NOT_ACCEPTED = "The backend did not accept this contract.";
const NO_ERRORS: FieldErrors = { form: [], byKey: {}, byField: {} };

type AgentsLoad = { state: "loading" } | { state: "ready"; agents: Agent[] } | { state: "error"; text: string };
// The folder the profiles are written for. Without one, only rules typed by hand are possible.
type FolderLoad = { state: "loading" } | { state: "ready"; folder: string | undefined } | { state: "error"; text: string };
type Check = { state: "idle" } | { state: "checking" } | { state: "done"; valid: boolean; view: FieldErrors };

const messagesIn = (view: FieldErrors): string[] => [
  ...view.form,
  ...Object.values(view.byKey).flat(),
  ...Object.values(view.byField).flat(),
];

// Agent and name errors sit under their own fields; any other field-level error is listed at the top of the form.
const formMessages = (view: FieldErrors): string[] => [
  ...view.form,
  ...Object.entries(view.byField)
    .filter(([field]) => field !== "name" && field !== "agentId")
    .flatMap(([, messages]) => messages),
];

const describedBy = (...ids: (string | false)[]): string | undefined => ids.filter(Boolean).join(" ") || undefined;

/** Each message is prefixed with "Error:" so the meaning does not rely on the red colour alone. */
function FieldMessages({ id, messages }: { id: string; messages: string[] }) {
  if (messages.length === 0) return null;
  return (
    <div id={id} className="field-errors">
      {messages.map((message, i) => (
        <p key={i} className="field-error">
          Error: {message}
        </p>
      ))}
    </div>
  );
}

function RuleGroup({
  id,
  index,
  rule,
  messages,
  focus,
  disabled,
  onChange,
  onRemove,
}: {
  id: string;
  index: number;
  rule: RuleDraft;
  /** The backend's errors for this rule. The draft keeps only the rule, not the field, so they link to every input. */
  messages: string[];
  focus: boolean;
  disabled: boolean;
  onChange: (patch: Partial<PolicyRuleInput>) => void;
  onRemove: () => void;
}) {
  const effectRef = useRef<HTMLSelectElement>(null);
  useEffect(() => {
    if (focus) effectRef.current?.focus();
  }, [focus]);

  const errorId = `${id}-errors`;
  const invalid = messages.length > 0;
  const link = {
    disabled,
    "aria-invalid": invalid || undefined,
    "aria-describedby": invalid ? errorId : undefined,
  };

  return (
    <fieldset className="rule">
      <legend>Rule {index + 1}</legend>
      <FieldMessages id={errorId} messages={messages} />
      <div className="field">
        <label htmlFor={`${id}-effect`}>Effect</label>
        <select
          id={`${id}-effect`}
          ref={effectRef}
          value={rule.effect}
          onChange={(e) => onChange({ effect: e.target.value as Effect })}
          {...link}
        >
          {EFFECTS.map((effect) => (
            <option key={effect} value={effect}>
              {effect}
            </option>
          ))}
        </select>
      </div>
      <div className="field">
        <label htmlFor={`${id}-action`}>Action</label>
        <select
          id={`${id}-action`}
          value={rule.actionKind}
          onChange={(e) => onChange({ actionKind: e.target.value as ActionKind })}
          {...link}
        >
          {ACTION_KINDS.map((kind) => (
            <option key={kind} value={kind}>
              {kind}
            </option>
          ))}
        </select>
      </div>
      <div className="field">
        <label htmlFor={`${id}-resource`}>Resource</label>
        <input
          id={`${id}-resource`}
          type="text"
          {...EXACT_TEXT}
          value={rule.resource}
          onChange={(e) => onChange({ resource: e.target.value })}
          {...link}
        />
      </div>
      <div className="field">
        <label htmlFor={`${id}-description`}>Description (optional)</label>
        <input
          id={`${id}-description`}
          type="text"
          value={rule.description ?? ""}
          onChange={(e) => onChange({ description: e.target.value })}
          {...link}
        />
      </div>
      <div className="field field-inline">
        <input
          id={`${id}-enabled`}
          type="checkbox"
          checked={rule.enabled}
          onChange={(e) => onChange({ enabled: e.target.checked })}
          {...link}
        />
        <label htmlFor={`${id}-enabled`}>Enabled</label>
      </div>
      <button type="button" className="button" disabled={disabled} onClick={onRemove}>
        Remove rule {index + 1}
      </button>
    </fieldset>
  );
}

export function ContractEditor({
  transport,
  onCreated,
  onCancel,
}: {
  transport: Transport;
  onCreated: (contract: SecurityContract) => void;
  onCancel: () => void;
}) {
  const idBase = useId();
  const [draft, setDraft] = useState<ContractDraft>(() => emptyDraft(""));
  const [agents, setAgents] = useState<AgentsLoad>({ state: "loading" });
  const [check, setCheck] = useState<Check>({ state: "idle" });
  const [pending, setPending] = useState(false);
  const [createError, setCreateError] = useState("");
  const [focusKey, setFocusKey] = useState<string | null>(null);
  const [folderLoad, setFolderLoad] = useState<FolderLoad>({ state: "loading" });
  const [profiles, setProfiles] = useState(loadProfiles);
  // The rules a profile filled in. Any edit makes a new array, so the profile stops showing as chosen.
  const [filled, setFilled] = useState<{ name: string; rules: RuleDraft[] } | null>(null);
  // The user's own rules, kept when a profile replaces them.
  const [replaced, setReplaced] = useState<RuleDraft[] | null>(null);
  const [showForms, setShowForms] = useState(false);
  const [profileName, setProfileName] = useState("");
  const [profileNotice, setProfileNotice] = useState("");
  const [deleteNotice, setDeleteNotice] = useState("");
  const [profileError, setProfileError] = useState("");
  const addRef = useRef<HTMLButtonElement>(null);
  const pickerRef = useRef<HTMLOutputElement>(null);
  const checkRef = useReturnFocus<HTMLButtonElement>(check.state === "checking");

  useEffect(() => {
    let active = true;
    transport.listAgents({}).then(
      (list) => {
        if (!active) return;
        setAgents({ state: "ready", agents: list });
        // Preselect the first agent so the draft has a valid agentId once the list arrives.
        setDraft((d) => (d.agentId === "" && list[0] !== undefined ? { ...d, agentId: list[0].id } : d));
      },
      (err: unknown) => {
        if (active) setAgents({ state: "error", text: errorLine(err) });
      },
    );
    return () => {
      active = false;
    };
  }, [transport]);

  useEffect(() => {
    let active = true;
    transport.getWorkspace({}).then(
      (workspace) => {
        if (active) setFolderLoad({ state: "ready", folder: workspace.workspaceRoot });
      },
      (err: unknown) => {
        if (active) setFolderLoad({ state: "error", text: errorLine(err) });
      },
    );
    return () => {
      active = false;
    };
  }, [transport]);

  // Deleting switches off the button that had focus, so move focus to the result.
  useEffect(() => {
    if (deleteNotice !== "") pickerRef.current?.focus();
  }, [deleteNotice]);

  // Bumped on every edit; a check answer for an older draft is dropped, never shown as current.
  const draftVersion = useRef(0);

  // Any edit makes earlier backend results stale, so they are cleared until the next check.
  const edit = (change: (d: ContractDraft) => ContractDraft): void => {
    draftVersion.current += 1;
    setDraft(change);
    setCheck({ state: "idle" });
  };

  const runCheck = async (): Promise<void> => {
    setCheck({ state: "checking" });
    const version = draftVersion.current;
    const result = await validateDraft(transport, draft);
    if (version !== draftVersion.current) return;
    // A transport failure carries a code; show it as "code: message", like the other screens.
    if (result.code !== undefined) result.view.form = result.view.form.map((m) => `${result.code}: ${m}`);
    if (!result.valid && messagesIn(result.view).length === 0) result.view.form.push(NOT_ACCEPTED);
    setCheck({ state: "done", valid: result.valid, view: result.view });
  };

  const create = async (): Promise<void> => {
    setPending(true);
    setCreateError("");
    const result = await submitDraft(transport, draft, true);
    if (result.ok) {
      // The parent unmounts this editor here, so nothing below runs after success.
      onCreated(result.contract);
      return;
    }
    setPending(false);
    setCreateError(`Error: ${result.code}: ${result.message}`);
    // submitDraft's own validation failure carries the field errors; place them next to the fields.
    if (result.view !== undefined) setCheck({ state: "done", valid: false, view: result.view });
  };

  const addRuleToDraft = (): void => {
    const next = addRule(draft);
    setFocusKey(next.rules[next.rules.length - 1]?.key ?? null);
    edit(() => next);
  };

  const folder = folderLoad.state === "ready" ? folderLoad.folder : undefined;
  const activeProfile = filled !== null && draft.rules === filled.rules ? filled.name : "";

  const pickProfile = (profile: Profile): void => {
    if (folder === undefined) return;
    const rules = toDrafts(fillFolder(profile.rules, folder));
    if (activeProfile === "" && draft.rules.length > 0) setReplaced(draft.rules);
    edit((d) => ({ ...d, rules, name: d.name === "" || d.name === filled?.name ? profile.name : d.name }));
    setFilled({ name: profile.name, rules });
    setShowForms(false);
    setFocusKey(null);
    setDeleteNotice("");
    setProfileNotice("");
    setProfileError("");
  };

  const keepProfile = (): void => {
    if (folder === undefined) return;
    const error = saveProfile(profileName, draft.rules, folder);
    setProfileError(error);
    setProfileNotice(error === "" ? `Saved ${profileName.trim()} on this computer.` : "");
    if (error !== "") return;
    setProfiles(loadProfiles());
    setDeleteNotice("");
    setFilled({ name: profileName.trim(), rules: draft.rules });
    setProfileName("");
  };

  const dropProfile = (name: string): void => {
    if (!deleteProfile(name)) {
      setDeleteNotice("This computer did not let the app delete the profile.");
      return;
    }
    setDeleteNotice(`Deleted ${name}. Its rules are still in the form.`);
    setProfileNotice("");
    setProfiles(loadProfiles());
    setFilled(null);
    setShowForms(false);
  };

  const pickerText = (): string => {
    if (deleteNotice !== "") return deleteNotice;
    if (folderLoad.state === "loading") return "Loading the folder…";
    if (folderLoad.state === "error") return `Profiles need the folder Claude works in. ${folderLoad.text}`;
    if (folder === undefined) return "Choose the folder Claude works in on Sessions first. Profiles are written for that folder.";
    if (activeProfile !== "")
      return `${activeProfile} filled in ${plural(draft.rules.length, "rule")} for ${folder}. Nothing is allowed until you create the contract.`;
    if (filled !== null) return "These are your own rules now, not a profile.";
    return "Pick a level or one of your profiles to fill in the rules. You can still change them.";
  };

  const view = check.state === "done" ? check.view : NO_ERRORS;
  // An untouched profile reads as a list. The backend's errors sit in the forms, so those open when there are any.
  const formsOpen = activeProfile === "" || showForms || Object.keys(view.byKey).length > 0;
  const agentsReady = agents.state === "ready" && agents.agents.length > 0;
  const busy = pending || check.state === "checking";
  const statusText =
    check.state === "checking"
      ? "Checking…"
      : check.state !== "done"
        ? ""
        : check.valid
          ? "The backend found no problems."
          : "The check did not pass. See the errors above.";
  const formErrors = formMessages(view);
  const nameErrors = view.byField.name ?? [];
  const agentErrors = view.byField.agentId ?? [];
  const nameId = `${idBase}-name`;
  const agentId = `${idBase}-agent`;
  const intentId = `${idBase}-intent`;

  return (
    <section className="editor" aria-labelledby={`${idBase}-heading`}>
      <h2 id={`${idBase}-heading`}>New contract</h2>
      {formErrors.length > 0 && (
        <div className="form-errors" role="alert">
          {formErrors.map((message, i) => (
            <p key={i} className="field-error">
              Error: {message}
            </p>
          ))}
        </div>
      )}

      <div className="field">
        <label htmlFor={agentId}>Agent</label>
        <select
          id={agentId}
          value={draft.agentId}
          disabled={!agentsReady || pending}
          aria-invalid={agentErrors.length > 0 || undefined}
          aria-describedby={describedBy(agentErrors.length > 0 && `${agentId}-errors`)}
          onChange={(e) => edit((d) => ({ ...d, agentId: e.target.value }))}
        >
          {agents.state === "loading" && <option value="">Loading agents…</option>}
          {agents.state === "ready" &&
            agents.agents.map((agent) => (
              <option key={agent.id} value={agent.id}>
                {agent.displayName}
              </option>
            ))}
        </select>
        {agents.state === "error" && (
          <p role="alert" className="field-error">
            {agents.text}
          </p>
        )}
        {agents.state === "ready" && agents.agents.length === 0 && <p className="muted">No agents registered.</p>}
        <FieldMessages id={`${agentId}-errors`} messages={agentErrors} />
      </div>

      <ProfilePicker
        own={profiles}
        active={activeProfile}
        disabled={folder === undefined || pending}
        onPick={pickProfile}
        onDelete={dropProfile}
      />
      <output className="hint" ref={pickerRef} tabIndex={-1}>
        {pickerText()}
      </output>
      {replaced !== null && activeProfile !== "" && (
        <button
          type="button"
          className="button"
          disabled={pending}
          onClick={() => {
            edit((d) => ({ ...d, rules: replaced }));
            setReplaced(null);
            addRef.current?.focus();
          }}
        >
          Put my rules back
        </button>
      )}

      <div className="field">
        <label htmlFor={nameId}>Name</label>
        <input
          id={nameId}
          type="text"
          value={draft.name}
          disabled={pending}
          aria-invalid={nameErrors.length > 0 || undefined}
          aria-describedby={describedBy(nameErrors.length > 0 && `${nameId}-errors`)}
          onChange={(e) => edit((d) => ({ ...d, name: e.target.value }))}
        />
        <FieldMessages id={`${nameId}-errors`} messages={nameErrors} />
      </div>

      <div className="field">
        <label htmlFor={intentId}>Intent (optional)</label>
        <textarea
          id={intentId}
          rows={3}
          value={draft.intent}
          disabled={pending}
          aria-describedby={`${intentId}-hint`}
          onChange={(e) => edit((d) => ({ ...d, intent: e.target.value }))}
        />
        <p id={`${intentId}-hint`} className="hint">
          {INTENT_HINT}
        </p>
      </div>

      <h3>Rules</h3>
      <p className="hint">{RULES_NOTE}</p>
      <p className="hint">{RESOURCE_NOTE}</p>
      {activeProfile !== "" && (
        <>
          <ul className="rule-list">
            {draft.rules.map((rule) => (
              <li key={rule.key}>
                <RuleLine {...rule} />
                {rule.description !== undefined && <span className="muted">{rule.description}</span>}
              </li>
            ))}
          </ul>
          <button
            type="button"
            className="button"
            aria-expanded={formsOpen}
            disabled={pending}
            onClick={() => setShowForms(!formsOpen)}
          >
            Change these rules
          </button>
        </>
      )}
      {(formsOpen ? draft.rules : []).map((rule, index) => (
        <RuleGroup
          key={rule.key}
          id={`${idBase}-rule-${rule.key}`}
          index={index}
          rule={rule}
          messages={view.byKey[rule.key] ?? []}
          focus={rule.key === focusKey}
          disabled={pending}
          onChange={(patch) => edit((d) => updateRule(d, rule.key, patch))}
          onRemove={() => {
            edit((d) => removeRule(d, rule.key));
            // The removed rule held focus, so move it to the control that is still there.
            addRef.current?.focus();
          }}
        />
      ))}
      <button type="button" className="button" ref={addRef} onClick={addRuleToDraft} disabled={pending}>
        Add rule
      </button>

      <div className="field">
        <label htmlFor={`${idBase}-profile`}>Save these rules as a profile</label>
        <div className="row">
          <input
            id={`${idBase}-profile`}
            type="text"
            placeholder="Profile name"
            value={profileName}
            disabled={folder === undefined || pending}
            aria-invalid={profileError !== "" || undefined}
            aria-describedby={describedBy(`${idBase}-profile-hint`, profileError !== "" && `${idBase}-profile-error`)}
            onChange={(e) => setProfileName(e.target.value)}
          />
          <button type="button" className="button" disabled={folder === undefined || pending} onClick={keepProfile}>
            Save profile
          </button>
        </div>
        <p id={`${idBase}-profile-hint`} className="hint">
          Kept on this computer only. It allows nothing until you create a contract with it.
        </p>
        <output className="hint">{profileNotice}</output>
        {profileError !== "" && (
          <p role="alert" id={`${idBase}-profile-error`} className="field-error">
            Error: {profileError}
          </p>
        )}
      </div>

      <output className="check-status">
        {statusText}
      </output>
      <div className="editor-actions">
        <button type="button" className="button" ref={checkRef} disabled={busy} onClick={() => void runCheck()}>
          {check.state === "checking" ? "Checking…" : "Check with backend"}
        </button>
        <ConfirmControl
          label="Create contract…"
          busyLabel="Creating…"
          title="Create and activate this contract?"
          consequence={CREATE_CONSEQUENCE}
          confirmLabel="Create"
          busy={pending}
          disabled={!agentsReady || busy}
          onConfirm={create}
        />
        <button type="button" className="button" disabled={pending} onClick={onCancel}>
          Cancel
        </button>
      </div>
      {createError !== "" && (
        <p role="alert" className="notice-error">
          {createError}
        </p>
      )}
    </section>
  );
}
