import { useEffect, useId, useRef, useState } from "react";
import type { CloudModelStatus, CloudProvider, Transport } from "@sentinel/shared-types";
import { ConfirmControl } from "../components/ConfirmControl";
import { errorLine } from "../components/errorLine";
import { EXACT_TEXT } from "../components/exactText";
import { COMPANY } from "../contracts/company";

const PROVIDERS: CloudProvider[] = ["anthropic", "openai", "gemini"];
const HINT =
  "Signing in to Claude Code, Codex or Google Antigravity is the simpler choice: there is no key to manage. An API key is an extra option and is off until you turn it on. Keys are kept in your system keychain, and every provider is off again after the app restarts.";

function stateText(status: CloudModelStatus): string {
  switch (status.state) {
    case "disabled":
      return status.keyConfigured ? "Off. A key is saved." : "Off. No key is saved.";
    case "key_missing":
      return "On, but no key is saved.";
    case "ready":
      return "On. The key was accepted.";
    case "unreachable":
      return "On, but the provider could not be reached.";
    case "error":
      return "On, but the key was refused or could not be checked.";
    default:
      return "Not ready. The state is not recognised.";
  }
}

/** One provider. The key stays in the input until it is sent: it is never put in React state or shown again. */
function Provider({
  transport,
  provider,
  loaded,
}: {
  transport: Transport;
  provider: CloudProvider;
  loaded: CloudModelStatus | undefined;
}) {
  const idBase = useId();
  const keyRef = useRef<HTMLInputElement>(null);
  const [hasKey, setHasKey] = useState(false);
  const [model, setModel] = useState("");
  const [consented, setConsented] = useState(false);
  const [saved, setSaved] = useState<CloudModelStatus | undefined>(undefined);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  // An answer to a change is newer than the one loaded on open.
  const status = saved ?? loaded;
  const company = COMPANY[provider];

  const clearKeyField = (): void => {
    if (keyRef.current !== null) keyRef.current.value = "";
    setHasKey(false);
  };

  const run = async (change: () => Promise<CloudModelStatus>): Promise<void> => {
    setBusy(true);
    setError("");
    // Consent covers one save.
    setConsented(false);
    try {
      setSaved(await change());
    } catch (err: unknown) {
      setError(errorLine(err));
    } finally {
      setBusy(false);
    }
  };

  const save = (): Promise<void> => {
    const apiKey = keyRef.current?.value.trim() ?? "";
    const modelName = model.trim();
    clearKeyField();
    return run(() =>
      transport.configureCloudModel({
        provider,
        enabled: true,
        consentToSendIntent: true,
        ...(apiKey === "" ? {} : { apiKey }),
        ...(modelName === "" ? {} : { modelName }),
      }),
    );
  };

  const turnOff = (): Promise<void> => {
    clearKeyField();
    return run(() => transport.configureCloudModel({ provider, enabled: false, consentToSendIntent: false }));
  };

  const keyField = `${idBase}-key`;
  const modelField = `${idBase}-model`;
  const consentField = `${idBase}-consent`;
  const missingId = `${idBase}-missing`;
  const keyAvailable = hasKey || status?.keyConfigured === true;
  const missing = !keyAvailable ? "Enter a key first." : !consented ? "Tick the consent box to turn this on." : "";

  return (
    <fieldset className="rule">
      <legend>{company}</legend>
      <output className="check-status">{status === undefined ? "" : stateText(status)}</output>
      <div className="field">
        <label htmlFor={keyField}>{company} API key</label>
        <input
          id={keyField}
          type="password"
          autoComplete="off"
          spellCheck={false}
          ref={keyRef}
          onChange={(e) => setHasKey(e.target.value.trim() !== "")}
        />
      </div>
      <div className="field">
        <label htmlFor={modelField}>{company} model name (optional)</label>
        <input
          id={modelField}
          type="text"
          {...EXACT_TEXT}
          maxLength={100}
          placeholder={status?.modelName ?? "Default model"}
          value={model}
          onChange={(e) => setModel(e.target.value)}
        />
      </div>
      <div className="field field-inline">
        <input id={consentField} type="checkbox" checked={consented} onChange={(e) => setConsented(e.target.checked)} />
        <label htmlFor={consentField}>
          Send my task description to {company} when I draft with this key. This may cost money.
        </label>
      </div>
      {missing !== "" && (
        <p id={missingId} className="hint">
          {missing}
        </p>
      )}
      <div className="editor-actions">
        <button
          type="button"
          className="button"
          aria-label={`Save and turn on ${company}`}
          aria-describedby={missing === "" ? undefined : missingId}
          disabled={busy || missing !== ""}
          onClick={() => void save()}
        >
          {busy ? "Saving…" : "Save"}
        </button>
        {status?.consentedAt !== undefined && (
          <button
            type="button"
            className="button"
            aria-label={`Turn off ${company}`}
            disabled={busy}
            onClick={() => void turnOff()}
          >
            Turn off
          </button>
        )}
        {status?.keyConfigured === true && (
          <ConfirmControl
            label="Remove key"
            busyLabel="Removing…"
            name={`Remove key for ${company}`}
            title={`Remove the ${company} key?`}
            consequence="The key is deleted from your system keychain and this provider is turned off."
            confirmLabel="Remove"
            busy={busy}
            danger
            onConfirm={() => {
              clearKeyField();
              return run(() => transport.clearCloudKey({ provider }));
            }}
          />
        )}
      </div>
      {error !== "" && (
        <p role="alert" className="notice-error">
          {error}
        </p>
      )}
    </fieldset>
  );
}

/** The extra option: drafting with the user's own API key. The backend keeps the key and decides what is allowed. */
export function CloudKeys({ transport }: { transport: Transport }) {
  const headingId = useId();
  const [statuses, setStatuses] = useState<CloudModelStatus[]>([]);
  const [loadError, setLoadError] = useState("");

  useEffect(() => {
    let active = true;
    transport.getCloudModelStatus({}).then(
      (list) => {
        if (active) setStatuses(list);
      },
      (err: unknown) => {
        if (active) setLoadError(errorLine(err));
      },
    );
    return () => {
      active = false;
    };
  }, [transport]);

  return (
    <section className="editor card" aria-labelledby={headingId}>
      <h2 id={headingId}>Use an API key instead</h2>
      <p className="hint">{HINT}</p>
      <p className="hint">Not tested with the live services yet.</p>
      {loadError !== "" && (
        <p role="alert" className="notice-error">
          {loadError}
        </p>
      )}
      {PROVIDERS.map((provider) => (
        <Provider
          key={provider}
          transport={transport}
          provider={provider}
          loaded={statuses.find((s) => s.provider === provider)}
        />
      ))}
    </section>
  );
}
