// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { App, SECTIONS } from "./App";
import styles from "./styles.css?raw";
import { expectNoAxeViolations } from "./test/axe";
import { setTheme } from "./theme";
import { MockTransport } from "./transport/mock";

const transport = new MockTransport();
const theme = () => document.documentElement.dataset.theme;

beforeEach(() => setTheme("system"));
afterEach(cleanup);

describe("theme", () => {
  it("cycles System, Light, Dark from the header, and keeps the choice", async () => {
    render(<App transport={transport} />);
    expect(theme()).toBeUndefined();
    fireEvent.click(screen.getByRole("button", { name: "Theme: System. Change to Light" }));
    expect(theme()).toBe("light");
    fireEvent.click(screen.getByRole("button", { name: "Theme: Light. Change to Dark" }));
    expect(theme()).toBe("dark");
    expect(localStorage.getItem("sentinel-theme")).toBe("dark");
    fireEvent.click(screen.getByRole("button", { name: "Theme: Dark. Change to System" }));
    expect(theme()).toBeUndefined();
  });

  // The targets in DESIGN.md: 4.5:1 for text and 3:1 for control borders, focus rings and marks.
  const tokens = new Map(
    [...styles.matchAll(/--([\w-]+): light-dark\((#[0-9a-f]{6}), (#[0-9a-f]{6})\)/g)].map((m) => [m[1], [m[2], m[3]]]),
  );
  const luminance = (hex: string): number => {
    const [r, g, b] = [1, 3, 5].map((i) => {
      const c = parseInt(hex.slice(i, i + 2), 16) / 255;
      return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
    });
    return 0.2126 * r + 0.7152 * g + 0.0722 * b;
  };
  const contrast = (a: string, b: string): number => {
    const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
    return (hi + 0.05) / (lo + 0.05);
  };
  const TEXT = ["text-primary", "text-secondary", "red-denied", "amber-approval", "violet-mock"];
  const MARKS = ["border-strong", "focus-ring", "amber-mark"];

  it.each([
    ["light", 0],
    ["dark", 1],
  ] as const)("meets the contrast targets in the %s theme", (_name, mode) => {
    const colour = (name: string): string => tokens.get(name)?.[mode] ?? `missing token ${name}`;
    const low: string[] = [];
    for (const [names, target, grounds] of [
      [TEXT, 4.5, ["bg", "surface", "surface-raised"]],
      [MARKS, 3, ["bg", "surface"]],
    ] as const) {
      for (const name of names)
        for (const ground of grounds) {
          const ratio = contrast(colour(name), colour(ground));
          // Written so that NaN, from a missing token, also counts as too low.
          if (!(ratio >= target)) low.push(`${name} on ${ground}: ${ratio.toFixed(2)}`);
        }
    }
    expect(low).toEqual([]);
  });
});

describe("command palette and shortcuts", () => {
  const open = async () => {
    fireEvent.keyDown(document.body, { key: "k", ctrlKey: true });
    return screen.findByRole("dialog", { name: "Search commands" });
  };

  it("opens with Ctrl+K, filters, and goes to a screen with focus on its heading", async () => {
    render(<App transport={transport} />);
    const dialog = await open();
    const input = within(dialog).getByRole("searchbox");
    expect(document.activeElement).toBe(input);
    expect(within(dialog).getAllByRole("menuitem")).toHaveLength(SECTIONS.length + 3);
    fireEvent.change(input, { target: { value: "evid" } });
    const item = await within(dialog).findByRole("menuitem", { name: /Go to Evidence/ });
    await waitFor(() => expect(within(dialog).getAllByRole("menuitem")).toHaveLength(1));
    fireEvent.click(item);
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    const heading = screen.getByRole("heading", { level: 1, name: "Evidence" });
    await waitFor(() => expect(document.activeElement).toBe(heading));
  });

  it("changes the theme", async () => {
    render(<App transport={transport} />);
    fireEvent.click(within(await open()).getByRole("menuitem", { name: "Theme: Dark" }));
    expect(theme()).toBe("dark");
  });

  it("offers only screens and themes, never a security action", async () => {
    render(<App transport={transport} />);
    const names = within(await open()).getAllByRole("menuitem").map((item) => item.textContent ?? "");
    expect(names.every((name) => /^(Go to|Theme:) /.test(name))).toBe(true);
    await expectNoAxeViolations(document.body);
  });

  it("Alt+digit opens a screen, but not while typing or while a dialog is open", async () => {
    render(<App transport={transport} />);
    fireEvent.keyDown(document.body, { code: `Digit${SECTIONS.indexOf("Settings") + 1}`, altKey: true });
    expect(screen.getByRole("heading", { level: 1, name: "Settings" })).toBeTruthy();
    fireEvent.keyDown(document.body, { code: "Digit9", key: "9", altKey: true });
    fireEvent.keyDown(document.body, { code: "Digit5", key: "5" });
    fireEvent.keyDown(await screen.findByLabelText("Model name"), { code: "Digit1", key: "1", altKey: true });
    expect(screen.getByRole("heading", { level: 1, name: "Settings" })).toBeTruthy();
    fireEvent.keyDown(await open(), { code: "Digit1", key: "1", altKey: true });
    expect(screen.getByRole("heading", { level: 1, hidden: true, name: "Settings" })).toBeTruthy();
  });
});
