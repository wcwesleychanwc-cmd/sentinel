import { useId, useState } from "react";
import { Button, Dialog, DialogTrigger, Heading, Modal } from "react-aria-components";

// The safe answer has the focus first, so Enter never confirms by accident.
const focusCancel = (button: HTMLButtonElement | null): void => button?.focus();

/**
 * A button that opens an alert dialog. onConfirm runs only after the dialog's confirm button is pressed,
 * and the dialog closes once it resolves. Busy labels replace the trigger and confirm text while pending.
 */
export function ConfirmControl({
  label,
  busyLabel,
  name,
  title,
  consequence,
  confirmLabel,
  busy,
  disabled = false,
  danger = false,
  onConfirm,
}: {
  label: string;
  busyLabel: string;
  /** Accessible name for the trigger; starts with the visible label so repeated triggers stay distinct. */
  name?: string;
  title: string;
  consequence: string;
  confirmLabel: string;
  busy: boolean;
  disabled?: boolean;
  danger?: boolean;
  onConfirm: () => Promise<void>;
}) {
  const [open, setOpen] = useState(false);
  const consequenceId = useId();
  const tone = danger ? "danger-button" : "button";
  return (
    <DialogTrigger isOpen={open} onOpenChange={setOpen}>
      <Button className={tone} isDisabled={busy || disabled} aria-label={busy ? undefined : name}>
        {busy ? busyLabel : label}
      </Button>
      <Modal className="modal" isDismissable={!busy} isKeyboardDismissDisabled={busy}>
        <Dialog role="alertdialog" className="dialog" aria-describedby={consequenceId}>
          {({ close }) => (
            <>
              <Heading slot="title" level={2}>
                {title}
              </Heading>
              <p id={consequenceId}>{consequence}</p>
              <div className="dialog-actions">
                {/* aria-disabled, not disabled: a disabled button would drop the keyboard focus it holds. */}
                <button
                  type="button"
                  className="button"
                  ref={focusCancel}
                  aria-disabled={busy}
                  onClick={busy ? undefined : close}
                >
                  Cancel
                </button>
                <Button
                  className={danger ? "danger-button" : "button button-primary"}
                  isDisabled={busy}
                  onPress={async () => {
                    await onConfirm();
                    close();
                  }}
                >
                  {busy ? busyLabel : confirmLabel}
                </Button>
              </div>
            </>
          )}
        </Dialog>
      </Modal>
    </DialogTrigger>
  );
}
