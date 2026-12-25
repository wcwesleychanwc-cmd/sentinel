import { Autocomplete, Dialog, Input, Menu, MenuItem, Modal, ModalOverlay, SearchField, useFilter } from "react-aria-components";
import { setTheme, THEME_TEXT, THEMES } from "../theme";
import { Icon, type IconName } from "./Icon";

// Opening the palette is the request to type in it. Not autoFocus: this also works after the dialog moves focus to itself.
const focusInput = (input: HTMLInputElement | null): void => input?.focus();

/** Jumps to a section or changes the theme. It never approves, creates, revokes or clears anything. */
export function CommandPalette<S extends IconName>({
  sections,
  isOpen,
  onOpenChange,
  onSection,
}: {
  sections: readonly S[];
  isOpen: boolean;
  onOpenChange: (open: boolean) => void;
  onSection: (section: S) => void;
}) {
  const { contains } = useFilter({ sensitivity: "base" });
  const commands: { id: string; text: string; icon: IconName; hint?: string; run: () => void }[] = [
    ...sections.map((name, i) => ({
      id: name,
      text: `Go to ${name}`,
      icon: name,
      hint: `Alt+${i + 1}`,
      run: () => onSection(name),
    })),
    ...THEMES.map((theme) => ({
      id: `theme-${theme}`,
      text: `Theme: ${THEME_TEXT[theme]}`,
      icon: theme,
      run: () => setTheme(theme),
    })),
  ];

  return (
    <ModalOverlay className="modal palette-overlay" isOpen={isOpen} onOpenChange={onOpenChange} isDismissable>
      <Modal className="palette">
        <Dialog aria-label="Search commands">
          <Autocomplete filter={contains}>
            <SearchField aria-label="Search commands">
              <Icon name="search" />
              <Input ref={focusInput} placeholder="Go to a screen or change the theme" />
            </SearchField>
            <Menu
              aria-label="Commands"
              items={commands}
              onAction={(key) => {
                onOpenChange(false);
                commands.find((command) => command.id === key)?.run();
              }}
              renderEmptyState={() => <p className="muted">No matching command.</p>}
            >
              {(command) => (
                <MenuItem id={command.id} textValue={command.text}>
                  <Icon name={command.icon} />
                  <span>{command.text}</span>
                  {command.hint !== undefined && <kbd>{command.hint}</kbd>}
                </MenuItem>
              )}
            </Menu>
          </Autocomplete>
        </Dialog>
      </Modal>
    </ModalOverlay>
  );
}
