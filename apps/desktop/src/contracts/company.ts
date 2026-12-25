import type { CloudProvider } from "@sentinel/shared-types";

/** Who receives the task description when an API key is used. */
export const COMPANY: Record<CloudProvider, string> = {
  anthropic: "Anthropic",
  openai: "OpenAI",
  gemini: "Google",
};
