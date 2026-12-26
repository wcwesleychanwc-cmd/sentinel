import { useId } from "react";
import { grantOf, KIND_TEXT, LEVEL_NOTE, LEVELS, type Profile } from "../contracts/profiles";
import { ConfirmControl } from "./ConfirmControl";

/** The safety slider and the user's own profiles. Picking one only fills in the form; `active` names the one the rules still match. */
export function ProfilePicker({
  own,
  active,
  disabled,
  onPick,
  onDelete,
}: {
  own: Profile[];
  active: string;
  disabled: boolean;
  onPick: (profile: Profile) => void;
  onDelete: (name: string) => void;
}) {
  const id = useId();
  const level = LEVELS.find((l) => l.name === active);
  const mine = own.find((p) => p.name === active);
  return (
    <>
      <fieldset className="levels" disabled={disabled} aria-describedby={`${id}-hint`}>
        <legend>Safety level</legend>
        {/* Radio buttons drawn as a slider: every stop has a name, and none is chosen until the user picks one. */}
        <div className="level-slider">
          {LEVELS.map((l) => (
            // Entering a stop with the button held is a drag along the slider.
            <label
              key={l.name}
              onPointerEnter={(e) => {
                if (e.buttons !== 1 || disabled || l === level) return;
                e.currentTarget.control?.focus();
                onPick(l);
              }}
            >
              <input type="radio" name={`${id}-level`} checked={l === level} onChange={() => onPick(l)} />
              {l.name}
            </label>
          ))}
          <span className="level-knob" aria-hidden="true" />
        </div>
        <p id={`${id}-hint`} className="hint">
          {level?.hint ?? "Loosest on the left, strictest on the right."}
        </p>
        {level !== undefined && (
          <>
            <dl className="level-grants">
              {KIND_TEXT.map(([kind, text]) => (
                <div key={kind}>
                  <dt>{text}</dt>
                  <dd>{grantOf(level, kind)}</dd>
                </div>
              ))}
            </dl>
            <p className="hint">{LEVEL_NOTE}</p>
          </>
        )}
      </fieldset>
      <div className="field">
        <label htmlFor={`${id}-own`}>My profiles</label>
        <div className="row">
          <select
            id={`${id}-own`}
            value={mine?.name ?? ""}
            disabled={disabled || own.length === 0}
            onChange={(e) => {
              const picked = own.find((p) => p.name === e.target.value);
              if (picked !== undefined) onPick(picked);
            }}
          >
            <option value="">{own.length === 0 ? "None saved yet" : "Choose a profile"}</option>
            {own.map((p) => (
              <option key={p.name} value={p.name}>
                {p.name}
              </option>
            ))}
          </select>
          {own.length > 0 && (
            <ConfirmControl
              label="Delete profile…"
              busyLabel="Deleting…"
              title={`Delete the profile ${active}?`}
              consequence="It is removed from this computer. Contracts you made with it stay as they are."
              confirmLabel="Delete"
              busy={false}
              disabled={disabled || mine === undefined}
              danger
              onConfirm={async () => onDelete(active)}
            />
          )}
        </div>
      </div>
    </>
  );
}
