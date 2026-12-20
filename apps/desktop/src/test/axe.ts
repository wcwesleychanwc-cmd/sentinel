import axe from "axe-core";
import { expect } from "vitest";

/** Runs axe on a rendered container and asserts no violations. */
export async function expectNoAxeViolations(container: Element): Promise<void> {
  // shortcut: jsdom does not compute layout or real colours, so colour-contrast is checked in a browser instead.
  const results = await axe.run(container, { rules: { "color-contrast": { enabled: false } } });
  expect(results.violations.map((violation) => `${violation.id}: ${violation.help}`)).toEqual([]);
}
