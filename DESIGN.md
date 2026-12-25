# Design

Status: the colour tokens are in `apps/desktop/src/styles.css`. The rest is the target; parts of it, such as icons and Live Lens, are not built. Contract data shapes come from [INTERFACES.md](INTERFACES.md). Owner: Developer 2, with Developer 1 reviewing any change to provenance or verification styling.

Visual direction: dark navy and charcoal, quiet and precise. Colour carries meaning only in combination with an icon and a text label.

## Colour tokens

Contrast ratios are WCAG 2.x, computed with the relative luminance formula. Targets: 4.5:1 for text, 3:1 for non-text UI (borders, focus rings, icons).

Backgrounds: `bg-navy` `#0B1426`. `surface-charcoal` `#1F2328`. `surface-raised` `#2A2F36`.

| Token | Hex | Meaning | On bg-navy | On surface-charcoal | On surface-raised |
|-------|-----|---------|-----------:|--------------------:|------------------:|
| text-primary | `#E8EDF3` | Body and headings | 15.62 | 13.42 | 11.45 |
| text-secondary | `#A9B4C2` | Captions and metadata | 8.75 | 7.52 | 6.41 |
| emerald-verified | `#34D399` | Verified authorization and verified protection only | 9.56 | 8.22 | 7.01 |
| amber-approval | `#FBBF24` | Approval needed, pending, warnings | 11.01 | 9.46 | 8.07 |
| red-denied | `#F87171` | Denied, failed, fail-closed | 6.65 | 5.71 | 4.87 |
| violet-mock | `#C4B5FD` | Mock or simulated data only | 9.96 | 8.56 | 7.30 |
| focus-ring | `#60A5FA` | Keyboard focus indicator | 7.23 | 6.21 | 5.30 |
| border-strong | `#6B7685` | Control borders (non-text, 3:1 target) | 3.99 | 3.43 | 2.92 |

Notes:

- `border-strong` clears 3:1 on bg-navy and surface-charcoal. It does not clear 3:1 on surface-raised, so use it only on the first two.
- Filled badges use `bg-navy` (`#0B1426`) as text. Contrast on each fill: emerald 9.56, amber 11.01, red 6.65, violet 9.96.
- No token is used as a background for body text.

## Status and provenance styling

| State | Colour | Icon | Label | Rule |
|-------|--------|------|-------|------|
| Verified authorization | emerald | check | "Verified" | Only when the decision is `provenance: "real"` and the enforcement capability has `verified: true` |
| Approval needed or pending | amber | clock | "Approval needed" | `require_approval` or pending `ApprovalRequest` |
| Denied or failed | red | cross | "Denied" or "Failed" | `deny`, `expired`, `failed`, or any fail-closed state |
| Mock data | violet, dashed border | dashed box | "MOCK" | Any `provenance: "mock"` object |
| Simulated data | violet, dashed border | dashed box | "SIMULATED" | Any `provenance: "simulated"` object |
| Unverified enforcement | text-secondary, border-strong outline | info | "Unverified" | `enforced` or `advisory` with `verified: false` |
| Advisory | text-secondary, border-strong outline | info | "Advisory" | `status: advisory`, local model output |

Rules:

- Mock and simulated data never use emerald, and never appear in the verified-protection area. A mock badge is visible on every screen that shows mock data, including tooltips and exports.
- An `enforced` status with `verified: false` is displayed as "Unverified", never as protection.
- Colour is never the only signal. Every state has an icon and a text label.
- Amber means "you need to act". Red means "blocked". Neither implies protection.

## Typography

- **UI font:** `system-ui, -apple-system, "Segoe UI", Roboto, sans-serif`.
- **Monospace** for IDs, paths and rule patterns: `ui-monospace, "SF Mono", Menlo, Consolas, monospace`.
- **Scale (px):** 12, 14, 16, 20, 24, 32. Body text 16 or 14. Minimum 12 for captions, which must still pass contrast.
- **Line height:** 1.5 for body text, 1.25 for headings.
- Long IDs and paths wrap or truncate with a full-value tooltip and a copy control. They are never silently cut.

## Spacing, shape and layout

- **Spacing scale (px):** 4, 8, 12, 16, 24, 32, 48. Use only these values.
- **Radius:** 4 for inputs and badges, 8 for cards and dialogs.
- **Layout:** dark theme only in v1. The primary navigation is a persistent left list. Content uses a single column on narrow windows.

## Keyboard and focus

- Every action is reachable by keyboard. Tab order follows the visual order.
- Focus ring: 2 px solid `focus-ring` with a 2 px offset. It is never removed, and it is visible on all interactive elements.
- Dialogs trap focus, close on Escape, and return focus to the element that opened them.
- **Approval dialogs** place initial focus on "Deny", the safe default. Approve requires a deliberate action.
- Graph views (Blast Radius) have a keyboard-navigable list with the same nodes. Charts have a table alternative (see [ROADMAP.md](ROADMAP.md), P5).

## Motion

- Transitions are 150 ms ease-out for state changes. No transition exceeds 300 ms.
- No looping or autoplaying animation.
- `prefers-reduced-motion: reduce` disables transitions and graph layout animation. Countdowns remain as text updates, announced politely and not on every second.

## Accessibility of live data

- Live Lens and approval countdowns use polite live regions, throttled so screen readers are not flooded.
- Approval expiry is announced once as a state change, not on each tick.

## Tooling

- Shared UI primitives are chosen after licence checks (`P0-D2-03`). Tailwind tokens map to the table above. No ad hoc hex values in components.
