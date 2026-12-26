// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import type { CloudModelState, CloudModelStatus, CloudProvider, Transport } from "@sentinel/shared-types";
import { afterEach, describe, expect, it, vi } from "vitest";
import { expectNoAxeViolations } from "../test/axe";
import { CloudKeys } from "./CloudKeys";

afterEach(cleanup);

// Synthetic values only.
const KEY = "SYNTHETIC-KEY-MARKER-0001";
const status = (
  provider: CloudProvider,
  state: CloudModelState,
  overrides: Partial<CloudModelStatus> = {},
): CloudModelStatus => ({
  provider,
  state,
  keyConfigured: false,
  authority: "advisory",
  lastCheckedAt: "2026-12-20T09:00:00Z",
  provenance: "simulated",
  ...overrides,
});
const on = { keyConfigured: true, consentedAt: "2026-12-20T09:00:00Z" };

const renderKeys = async (overrides: Partial<Transport> = {}) => {
  const transport = {
    getCloudModelStatus: vi.fn(async () => [status("anthropic", "disabled")]),
    configureCloudModel: vi.fn(async () => status("anthropic", "ready", on)),
    clearCloudKey: vi.fn(async () => status("anthropic", "disabled")),
    ...overrides,
  } as unknown as Transport;
  const view = render(
    <main>
      <CloudKeys transport={transport} />
    </main>,
  );
  await waitFor(() => expect(transport.getCloudModelStatus).toHaveBeenCalled());
  return { ...view, transport };
};
const card = (company: string) => within(screen.getByRole("group", { name: company }));
const keyInput = () => screen.getByLabelText("Anthropic API key") as HTMLInputElement;
const saveButton = () => screen.getByRole("button", { name: "Save and turn on Anthropic" });
const consent = () => card("Anthropic").getByRole("checkbox") as HTMLInputElement;

describe("Settings: API keys", () => {
  it("starts with every provider off, the key hidden and sign-in named as the simpler choice", async () => {
    await renderKeys();

    expect(await card("Anthropic").findByText("Off. No key is saved.")).toBeTruthy();
    expect(screen.getByText(/is the simpler choice/)).toBeTruthy();
    expect(keyInput().type).toBe("password");
    expect(keyInput().getAttribute("autocomplete")).toBe("off");
    expect(consent().checked).toBe(false);
    expect(screen.queryByRole("button", { name: /^Turn off/ })).toBeNull();
  });

  it("needs a key and consent, then empties the field and never shows the key", async () => {
    const { transport, container } = await renderKeys();
    expect(saveButton().hasAttribute("disabled")).toBe(true);
    fireEvent.change(keyInput(), { target: { value: `  ${KEY} ` } });
    expect(saveButton().hasAttribute("disabled")).toBe(true);
    fireEvent.click(consent());
    fireEvent.click(saveButton());

    expect(await card("Anthropic").findByText("On. The key was accepted.")).toBeTruthy();
    expect(transport.configureCloudModel).toHaveBeenCalledWith({
      provider: "anthropic",
      enabled: true,
      consentToSendIntent: true,
      apiKey: KEY,
    });
    expect(keyInput().value).toBe("");
    expect(consent().checked).toBe(false);
    expect(container.ownerDocument.documentElement.outerHTML).not.toContain(KEY);
  });

  it("empties the key field when saving fails", async () => {
    await renderKeys({
      configureCloudModel: vi.fn(() => Promise.reject({ code: "internal", message: "no keychain" })),
    });
    fireEvent.change(keyInput(), { target: { value: KEY } });
    fireEvent.click(consent());
    fireEvent.click(saveButton());

    expect((await screen.findByRole("alert")).textContent).toBe("Error: internal: no keychain");
    expect(keyInput().value).toBe("");
    expect(document.documentElement.outerHTML).not.toContain(KEY);
  });

  it("Turn off withdraws consent", async () => {
    const configureCloudModel = vi.fn(async () => status("anthropic", "disabled", { keyConfigured: true }));
    await renderKeys({
      getCloudModelStatus: vi.fn(async () => [status("anthropic", "ready", on)]),
      configureCloudModel,
    });
    fireEvent.click(await screen.findByRole("button", { name: "Turn off Anthropic" }));

    expect(await card("Anthropic").findByText("Off. A key is saved.")).toBeTruthy();
    expect(configureCloudModel).toHaveBeenCalledWith({
      provider: "anthropic",
      enabled: false,
      consentToSendIntent: false,
    });
  });

  it("removes a key only after confirming", async () => {
    const clearCloudKey = vi.fn(async () => status("anthropic", "disabled"));
    await renderKeys({
      getCloudModelStatus: vi.fn(async () => [status("anthropic", "ready", on)]),
      clearCloudKey,
    });
    fireEvent.click(await screen.findByRole("button", { name: "Remove key for Anthropic" }));
    expect(clearCloudKey).not.toHaveBeenCalled();
    fireEvent.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Remove" }));

    // The page is hidden from roles until the dialog has closed.
    await screen.findByRole("group", { name: "Anthropic" });
    expect(await card("Anthropic").findByText("Off. No key is saved.")).toBeTruthy();
    expect(clearCloudKey).toHaveBeenCalledWith({ provider: "anthropic" });
  });

  it("passes an axe check", async () => {
    const { container } = await renderKeys({
      getCloudModelStatus: vi.fn(async () => [
        status("anthropic", "ready", on),
        status("openai", "unreachable", on),
        status("gemini", "disabled"),
      ]),
    });
    await card("Anthropic").findByText("On. The key was accepted.");
    await expectNoAxeViolations(container);
  });
});
