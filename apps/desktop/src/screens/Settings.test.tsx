// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { LocalModelState, LocalModelStatus, Transport } from "@sentinel/shared-types";
import { afterEach, describe, expect, it, vi } from "vitest";
import { expectNoAxeViolations } from "../test/axe";
import { Settings } from "./Settings";

afterEach(cleanup);

// Synthetic status, shaped like the backend's.
const model = (state: LocalModelState, overrides: Partial<LocalModelStatus> = {}): LocalModelStatus => ({
  provider: "openai_compatible",
  state,
  endpoint: "http://127.0.0.1:1234",
  authority: "advisory",
  lastCheckedAt: "2026-12-20T09:00:00Z",
  provenance: "simulated",
  ...overrides,
});

const DEFAULT_ENDPOINT = "http://127.0.0.1:1234";
const field = (name: string) => screen.getByRole("textbox", { name }) as HTMLInputElement;
const checkbox = () => screen.getByRole("checkbox", { name: "Use a local AI model" }) as HTMLInputElement;
const save = () => fireEvent.click(screen.getByRole("button", { name: "Save and check" }));

/** Renders Settings with the given backend answers; each test passes only the calls it needs. */
const renderSettings = (overrides: Partial<Transport> = {}) => {
  const transport = {
    getLocalModelStatus: vi.fn(async () => model("disabled")),
    configureLocalModel: vi.fn(async () => model("disabled")),
    getCloudModelStatus: vi.fn(async () => []),
    ...overrides,
  } as unknown as Transport;
  render(<Settings transport={transport} />);
  return transport;
};

describe("Settings: local AI model", () => {
  it("loads the current status on open and fills the form from it", async () => {
    renderSettings({
      getLocalModelStatus: vi.fn(async () => model("ready", { endpoint: "http://127.0.0.1:11434", modelName: "synthetic-model" })),
    });

    expect(await screen.findByText("Ready. Runs on this computer.")).toBeTruthy();
    expect(checkbox().checked).toBe(true);
    expect(field("Server address").value).toBe("http://127.0.0.1:11434");
    for (const label of ["Server address", "Model name"]) expect(field(label).getAttribute("autocapitalize")).toBe("none");
    expect(field("Model name").value).toBe("synthetic-model");
  });

  it("starts off with the default address when the status says disabled", async () => {
    renderSettings();

    expect(await screen.findByText("Off. Contracts are drafted without a local model.")).toBeTruthy();
    expect(checkbox().checked).toBe(false);
    expect(field("Server address").value).toBe(DEFAULT_ENDPOINT);
  });

  it("shows the model name the backend kept when it is saved blank", async () => {
    const kept = model("ready", { modelName: "synthetic-model" });
    renderSettings({ getLocalModelStatus: vi.fn(async () => kept), configureLocalModel: vi.fn(async () => kept) });
    await screen.findByText("Ready. Runs on this computer.");

    fireEvent.change(field("Model name"), { target: { value: "" } });
    save();

    await waitFor(() => expect(field("Model name").value).toBe("synthetic-model"));
  });

  it("keeps the default address and shows the error when the status cannot be read", async () => {
    renderSettings({ getLocalModelStatus: vi.fn(() => Promise.reject({ code: "internal", message: "down" })) });

    expect((await screen.findByRole("alert")).textContent).toBe("Error: internal: down");
    expect(field("Server address").value).toBe(DEFAULT_ENDPOINT);
  });

  it("does not overwrite what the user typed while the status is still loading", async () => {
    let answer!: (status: LocalModelStatus) => void;
    renderSettings({
      getLocalModelStatus: vi.fn(
        () =>
          new Promise<LocalModelStatus>((resolve) => {
            answer = resolve;
          }),
      ),
    });
    fireEvent.change(field("Server address"), { target: { value: "http://127.0.0.1:9999" } });

    await act(async () => answer(model("ready", { endpoint: "http://127.0.0.1:11434", modelName: "synthetic-model" })));

    expect(field("Server address").value).toBe("http://127.0.0.1:9999");
    expect(field("Model name").value).toBe("");
    expect(screen.getByText("Ready. Runs on this computer.")).toBeTruthy();
  });

  it("sends the typed settings, trimmed, and shows the state the backend returns", async () => {
    const configureLocalModel = vi.fn<Transport["configureLocalModel"]>(async () => model("unreachable"));
    renderSettings({ configureLocalModel });
    await screen.findByText("Off. Contracts are drafted without a local model.");

    fireEvent.click(checkbox());
    fireEvent.change(field("Server address"), { target: { value: `  ${DEFAULT_ENDPOINT}  ` } });
    fireEvent.change(field("Model name"), { target: { value: "  synthetic-model  " } });
    save();

    expect(await screen.findByText("Server not reachable. Start LM Studio or Ollama on this computer, then save and check again.")).toBeTruthy();
    expect(configureLocalModel).toHaveBeenCalledWith({ enabled: true, endpoint: DEFAULT_ENDPOINT, modelName: "synthetic-model" });
  });

  it("does not send a blank model name", async () => {
    const configureLocalModel = vi.fn<Transport["configureLocalModel"]>(async () => model("unreachable"));
    renderSettings({ configureLocalModel });
    await screen.findByText("Off. Contracts are drafted without a local model.");

    fireEvent.click(checkbox());
    save();

    await screen.findByText("Server not reachable. Start LM Studio or Ollama on this computer, then save and check again.");
    expect(configureLocalModel.mock.calls[0][0]).not.toHaveProperty("modelName");
  });

  it("says in plain words each state the backend reports", async () => {
    // Starts unreachable, so each saved answer is a change the test can see.
    const configureLocalModel = vi
      .fn<Transport["configureLocalModel"]>()
      .mockResolvedValueOnce(model("disabled"))
      .mockResolvedValueOnce(model("not_installed"))
      .mockResolvedValueOnce(model("unreachable"))
      .mockResolvedValueOnce(model("ready"));
    renderSettings({ getLocalModelStatus: vi.fn(async () => model("unreachable")), configureLocalModel });
    const expected = [
      "Off. Contracts are drafted without a local model.",
      "Model not found. Check the model name, and that the model is loaded in the server.",
      "Server not reachable. Start LM Studio or Ollama on this computer, then save and check again.",
      "Ready. Runs on this computer.",
    ];

    for (const text of expected) {
      save();
      expect(await screen.findByText(text, { selector: "output" })).toBeTruthy();
    }
  });

  it("shows a backend rejection as an error line", async () => {
    renderSettings({
      configureLocalModel: vi.fn(() => Promise.reject({ code: "invalid_argument", message: "endpoint must be local" })),
    });
    await screen.findByText("Off. Contracts are drafted without a local model.");

    save();

    expect((await screen.findByRole("alert")).textContent).toBe("Error: invalid_argument: endpoint must be local");
  });

  it("a failed save does not leave an earlier Ready on screen, and gives focus back to the button", async () => {
    renderSettings({
      getLocalModelStatus: vi.fn(async () => model("ready")),
      configureLocalModel: vi.fn(() => Promise.reject({ code: "internal", message: "down" })),
    });
    await screen.findByText("Ready. Runs on this computer.");

    save();

    expect((await screen.findByRole("alert")).textContent).toBe("Error: internal: down");
    expect(screen.queryByText("Ready. Runs on this computer.")).toBeNull();
    await waitFor(() => expect(document.activeElement).toBe(screen.getByRole("button", { name: "Save and check" })));
  });

  it("explains what the local model is and is not", async () => {
    renderSettings();
    expect(
      await screen.findByText(
        "Works with LM Studio or Ollama running on this computer. Only local addresses are accepted. The local model only drafts contracts and never decides. Settings are forgotten when the app closes.",
      ),
    ).toBeTruthy();
  });

  it("passes an axe check", async () => {
    const { container } = render(
      <main>
        <Settings transport={{ getCloudModelStatus: async () => [], getLocalModelStatus: async () => model("ready", { modelName: "synthetic-model" }), configureLocalModel: async () => model("ready") } as unknown as Transport} />
      </main>,
    );
    await screen.findByText("Ready. Runs on this computer.");
    await expectNoAxeViolations(container);
  });
});
