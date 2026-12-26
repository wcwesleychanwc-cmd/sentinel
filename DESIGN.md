# Design

Status: the colour tokens are in `apps/desktop/src/styles.css`, and `apps/desktop/src/theme.test.tsx` checks their contrast in both themes. The rest is the target, and parts of it are not built. Contract data shapes come from [INTERFACES.md](INTERFACES.md). Owner: Developer 2, with Developer 1 reviewing any change to provenance or verification styling.

Visual direction: sleek and minimal, in a light and a dark theme. Neutral surfaces, thin lines and one filled button per screen. Colour carries meaning only in combination with an icon and a text label.

## Colour tokens

Contrast ratios are WCAG 2.x, computed with the relative luminance formula. Targets: 4.5:1 for text, 3:1 for non-text UI (borders, focus rings, icons).

Backgrounds, light then dark: `bg` `#F7F8FA`, `#0B0F17`. `surface` `#FFFFFF`, `#121824`. `surface-raised` `#EEF1F5`, `#1A2230`.

Light theme:

| Token | Hex | Meaning | On bg | On surface | On surface-raised |
|-------|-----|---------|------:|-----------:|------------------:|
| text-primary | `#111827` | Body and headings | 16.69 | 17.74 | 15.66 |
| text-secondary | `#4B5565` | Captions and metadata | 7.09 | 7.54 | 6.65 |
| red-denied | `#B91C1C` | Denied, failed, fail-closed | 6.09 | 6.47 | 5.71 |
| amber-approval | `#8A4B00` | Approval needed, pending, warnings | 6.40 | 6.80 | 6.00 |
| violet-mock | `#6D28D9` | Mock or simulated data only | 6.69 | 7.10 | 6.27 |
| amber-mark | `#C96A04` | Amber bars and marks, never text | 3.56 | 3.79 | 3.34 |
| focus-ring | `#1D4ED8` | Keyboard focus indicator | 6.31 | 6.70 | 5.92 |
| border-strong | `#7A8494` | Control borders (non-text) | 3.56 | 3.78 | 3.34 |

Dark theme:

| Token | Hex | On bg | On surface | On surface-raised |
|-------|-----|------:|-----------:|------------------:|
| text-primary | `#E8EDF3` | 16.29 | 15.09 | 13.56 |
| text-secondary | `#A3AFBF` | 8.62 | 7.99 | 7.18 |
| red-denied | `#F87171` | 6.93 | 6.42 | 5.77 |
| amber-approval, amber-mark | `#FBBF24` | 11.49 | 10.64 | 9.56 |
| violet-mock | `#C4B5FD` | 10.39 | 9.62 | 8.65 |
| focus-ring | `#60A5FA` | 7.54 | 6.99 | 6.28 |
| border-strong | `#6B7685` | 4.16 | 3.85 | 3.46 |

Notes:

- `border` (`#DFE3EA`, `#232C3B`) is for decorative lines around cards and between rows. It is below 3:1 on purpose, so nothing may depend on seeing it. Controls use `border-strong`.
- Filled buttons use `bg` as text: on `text-primary` for the one main action of a screen, and on `red-denied` for buttons that deny or take something away at once.
- Verified protection has no colour token yet, because nothing is verified. Emerald stays reserved for it, and no other state may use green. "Allowed" is neutral.

## Status and provenance styling

| State | Colour | Icon | Label | Rule |
|-------|--------|------|-------|------|
| Verified authorization | none yet (see above) | check | "Verified" | Only when the decision is `provenance: "real"` and the enforcement capability has `verified: true` |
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
- **Theme:** light and dark. The app follows the computer's setting until the user picks one in the header, in Settings or with Ctrl+K. The choice is kept on the computer.
- **Times:** Evidence shows UTC, because it is a record to compare with other logs. Every other screen shows this computer's time. The tooltip always holds the exact backend value.
- **Layout:** the primary navigation is a persistent left list. Content uses a single column on narrow windows. On a wide window the navigation and the screen stay together in the middle, at most 1288 px wide, and the header lines up with them.
- **Safety level:** radio buttons drawn as a slider, so each stop has a name and works with the arrow keys. No stop is chosen until the user picks one, and a changed rule unselects it, so the slider never names rules that are not in the form.

## Keyboard and focus

- Every action is reachable by keyboard. Tab order follows the visual order.
- Focus ring: 2 px solid `focus-ring` with a 2 px offset. It is never removed, and it is visible on all interactive elements.
- Dialogs trap focus, close on Escape, and return focus to the element that opened them. A confirm dialog starts with the focus on "Cancel", so Enter never confirms by accident.
- A new screen starts at its top, with the focus on its heading.
- **Approval dialogs** place initial focus on "Deny", the safe default. Approve requires a deliberate action.
- Graph views (Blast Radius) have a keyboard-navigable list with the same nodes. Charts have a table alternative (see [ROADMAP.md](ROADMAP.md), P5).

## Motion

- Transitions are 150 ms ease-out for state changes. No transition exceeds 300 ms.
- A screen fades in and rises 4 px in 200 ms when it opens. Banners above it stay still.
- No looping or autoplaying animation.
- `prefers-reduced-motion: reduce` disables transitions and graph layout animation. Countdowns remain as text updates, announced politely and not on every second.

## Accessibility of live data

- Live Lens and approval countdowns use polite live regions, throttled so screen readers are not flooded.
- Approval expiry is announced once as a state change, not on each tick.

## Tooling

- Shared UI primitives are chosen after licence checks (`P0-D2-03`). Tailwind tokens map to the table above. No ad hoc hex values in components.
