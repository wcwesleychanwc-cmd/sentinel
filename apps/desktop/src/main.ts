import { createTransport, isMockMode } from "./transport";

const app = document.getElementById("app");
if (app === null) throw new Error("missing #app element");

const status = document.createElement("p");
app.append(status);

try {
  const transport = await createTransport();
  const appStatus = await transport.getAppStatus({});
  // Mock mode always shows the label, whatever the data says, and mock provenance shows it too.
  if (isMockMode() || appStatus.provenance === "mock") {
    document.title = "SENTINEL (DEMO: mock data)";
    const label = document.createElement("p");
    label.textContent = "MOCK DATA: not real protection";
    app.prepend(label);
  }
  status.textContent = `Backend ${appStatus.backendVersion}, platform ${appStatus.platform}`;
} catch (err) {
  const code = typeof err === "object" && err !== null && "code" in err ? String(err.code) : "internal";
  status.textContent = `Error: ${code}`;
}
