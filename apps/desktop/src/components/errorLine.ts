import type { ErrorEnvelope } from "@sentinel/shared-types";

// Fail closed: anything that is not an ErrorEnvelope is shown as an internal error.
export const errorLine = (err: unknown): string => {
  const envelope: ErrorEnvelope =
    typeof err === "object" && err !== null && "code" in err && "message" in err
      ? (err as ErrorEnvelope)
      : { code: "internal", message: "Unexpected error." };
  return `Error: ${envelope.code}: ${envelope.message}`;
};
