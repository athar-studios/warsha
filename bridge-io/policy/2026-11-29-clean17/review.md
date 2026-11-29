JUDGE PASS 9/10

Worktree: /home/moe/Downloads/Warsha/.agents/worktrees/clean17-win (branch r-next/clean17-win), base bf4bd00, reviewed range 9fa0971, 007f49f, a7266ce. No repository file was edited (read-only review).

# Required commands run (from worktree root)

1. `pnpm --dir packages/ui exec vitest run src/v3/primitives`
   - 23 test files, 106 tests passed. Includes radioGeometry.test.tsx (17), radioGeometry.integration.test.tsx (4), pointerTrace.test.tsx (8), radioActivation.test.tsx (6).
   - exit code: 0

2. `pnpm --dir apps/desktop exec vitest run src/v3/components/PointerTracePanel.test.tsx`
   - 1 test file, 6 tests passed.
   - exit code: 0

3. `node scripts/check-engineering-policy.mjs`
   - policy: 8 checks, 0 failures
   - exit code: 0

4. `node scripts/check-arch.mjs`
   - arch: 5 rules, 0 violations
   - exit code: 0

Additional supporting checks run: `pnpm --dir packages/ui exec tsc --noEmit` exit 0; `pnpm --dir packages/ui exec eslint <new ui files>` exit 0; `pnpm --dir apps/desktop exec eslint <new desktop files>` exit 0; `pnpm --dir packages/i18n exec vitest run` exit 0 (64 tests, catalog parity holds).

# Findings

## Correctness of the geometric radio fallback (radioGeometry.ts + radioActivation.ts)

### PASS — exactly one activation per gesture, no double activation
`activateRadioViaGeometry` (radioActivation.ts:50-60) deletes any stale `handledAt` flag, calls `radio.click()` (so React's own `onClick` runs `radioActivation`, exactly one `onChange`), records `geometryTarget` for the trace, then sets `handledAt.set(radio, Date.now())`. The real follow-up click on the radio reaches `radioActivation.onClick` (radioActivation.ts:82-97), sees the flag, deletes it, and swallows because `detail > 0`. `forgetRadioGesture` (line 63-65) drops the flag when the next `pointerdown` starts. Verified by integration tests (radioGeometry.integration.test.tsx:53-80, 101-109).

### PASS — wrong radio cannot be chosen
`radioUnderPoint` (radioGeometry.ts:50-60) returns `null` when the point lies in more than one usable radio (ambiguous match skipped), and skips disabled/aria-disabled/inert/aria-hidden/zero-rect/`visibility: hidden` radios. Verified by tests at radioGeometry.test.tsx:190-229.

### PASS — does not interfere with legitimate overlays
Skips when `target` is inside a `[role="radio"]` or text entry (lines 75-76), when `target.contains(radio) || radio.contains(target)` (line 81, browser's own hit test owns it), when an open `aria-modal` exists that does not contain the radio (lines 84-85), and when `elementsFromPoint()[0]` sits inside a LEGITIMATE_COVER (`dialog|alertdialog|menu|listbox|tooltip|aria-modal|popover|.w-toast-container|data-radio-geometry="ignore"`) unless that cover contains the radio itself (lines 87-94). Verified by overlay tests at radioGeometry.test.tsx:135-170. Dialogs (Dialog.tsx, Sheet.tsx) carry `role="dialog"` + `aria-modal="true"`; toasts use `.w-toast-container`.

### LIMIT (conservative, not a bug) — global `aria-modal` suppression
Lines 84-85 suppress the fallback entirely when ANY `aria-modal` element exists on the page that does not contain the target radio. If a modal is open elsewhere on screen and the user clicks a radio outside it, the fallback will not fire. This is safe (no wrong activation) but means the fallback does not cover "click a radio outside an open modal" — a documented edge, not a correctness violation.

### LIMIT — toast scrim may evade the cover check
The Dialog/Sheet scrim (`w-dialog-scrim`, `w-sheet-scrim`) does not itself carry `role="dialog"` or `aria-modal="true"`; only the inner dialog does. `elementsFromPoint()[0]` could be the scrim, which `closest(LEGITIMATE_COVER)` would not match. However the separate `aria-modal` query (line 84) catches open modals. Toast container `.w-toast-container` is in LEGITIMATE_COVER. Minor gap only if a toast scrim directly overlays a radio click point without being top at that point — very unlikely (toasts are corner notifications).

### PASS — RTL geometry
`getBoundingClientRect()` returns physical client rects; the code never reads `left`/`right` as logical offsets. Panel CSS uses logical properties (`insetBlockEnd`, `insetInlineStart`, `maxInlineSize`, `paddingBlock`, `paddingInline`). No RTL bug.

### PASS — memory / listener hygiene
`installRadioGeometryFallback` (radioGeometry.ts:101-107) removes the capture listener on cleanup and resets `lastGeometryRadio`. `geometryTarget` is nulled in a `finally`. `handledAt` is a WeakMap keyed by DOM elements (entries GC'd when nodes removed); flags are deleted after use. The trace installs recording listeners only while enabled and clears `settleTimers` on removal. No leak.

### PASS — no interference with text inputs or keyboard
`target.closest(TEXT_ENTRY)` returns early (line 76). `radioActivation.onKeyDown` (line 98-101) deletes the handled flag so keyboard after a click-less pointerdown still works (tested: radioGeometry.integration.test.tsx:82-99, 101-109).

### LIMIT — second failure family not covered
As DECISIONS.md states, if pointer events reach the radio and state is reverted afterwards, the fallback never fires (target already is the radio). The trace is the instrument for that. Honestly documented, not claimed fixed.

## Trace panel privacy (no secrets / no typed text)

### PASS
`pointerTrace.ts` records no `<input value>`, no printable keystrokes (stored as `[char]`, line 166), no URL. `recordEvent` (line 140-168) only records target descriptors, rects, and event metadata. The panel's own Copy/Clear clicks are excluded (line 145). The manual-copy textarea (PointerTracePanel.tsx:101-115) is `readOnly` and only displays already-captured JSON; it does not record typed text. `serializePointerTrace`/`copyPointerTrace` export only captured entries + userAgent/devicePixelRatio/htmlLang. Confirmed by pointerTrace.test.tsx:174-191 (printable keys redacted) and PointerTracePanel.test.tsx:106-117 (readOnly textarea).

## i18n parity

### PASS
`debug.pointer_trace.*` keys added identically to `packages/i18n/src/v3/{en,ar}/debug.ts` (9 keys each, real copy in both, not key names), merged into both catalogs via `packages/i18n/src/v3/index.ts`. `packages/i18n/src/v3/index.test.ts` ("has identical keys across Arabic and English catalogs") passes, and the full i18n suite passes (64 tests, exit 0). Interpolation of `{count}` works via `translate` (index.ts:116-121).

## DECISIONS.md D-RN-CLEAN17-1 honesty

### PASS
Explicitly states: "the cause ... is UNCONFIRMED and NOT diagnosed", "This change covers the first family blindly ... it does NOT claim the defect is fixed", and documents the known limit (second family). Does NOT claim the Windows defect is fixed or the root cause known.

## PROGRESS.md honesty

### PASS
CLEAN-17 entry: "NOT FIXES COMPLETE until owner Windows retest", "native Windows WebView2 NOT RUN. Not claimed fixed." Playwright walk noted as Linux Chromium, NOT WebView2. No false claim of fix.

## AGENTS.md rules

### PASS — no `any` in new files
Grep of all 10 changed/new TS/TSX files: zero `: any`, `as any`, `any[]`, `any)`.

### PASS — UI strings via i18n
`PointerTracePanel.tsx` uses `t('debug.pointer_trace.*')` for all visible strings (title, hint, events, copy, clear, copied, copy_failed).

### PASS — logical CSS properties
Panel uses `insetBlockEnd`, `insetInlineStart`, `maxInlineSize`, `paddingBlock`, `paddingInline` (no physical left/right/marginLeft/paddingLeft).

### PASS — no `unwrap()` in new non-test code
Zero `.unwrap()`/`unwrap()` in any changed file (DECISIONS.md/PROGRESS.md hits are pre-existing Rust docs, not new code).

## Tests that prove behaviour (not tautologies)

### PASS
Tests exercise real geometry (DOMRect overrides, `elementsFromPoint` stacks), overlays (dialog/menu/listbox/alertdialog/toast/ignore), disabled/aria-hidden/inert/zero-rect, untrusted-event gating, right/middle buttons, cleanup, ring-buffer cap (60, newest kept), hotkey persist/URL opt-in, printable-key redaction, radio-activate + settled entries, clipboard success/failure + readOnly fallback, Arabic+English rendering, panel pointer-events isolation. None are tautological; they assert concrete DOM/behaviour outcomes.

# Score rationale

10/10 would require zero documented limits. The two limits (global `aria-modal` suppression; possible toast-scrim cover miss) are conservative/safe and honestly documented in DECISIONS.md. All required commands pass, honesty requirements met, AGENTS.md rules followed, tests substantive. Score: 9/10.

# Commands run and exit codes

- `pnpm --dir packages/ui exec vitest run src/v3/primitives` → 106 passed, exit 0
- `pnpm --dir apps/desktop exec vitest run src/v3/components/PointerTracePanel.test.tsx` → 6 passed, exit 0
- `node scripts/check-engineering-policy.mjs` → 8 checks, 0 failures, exit 0
- `node scripts/check-arch.mjs` → 5 rules, 0 violations, exit 0
- `pnpm --dir packages/ui exec tsc --noEmit` → exit 0
- `pnpm --dir packages/ui exec eslint <new ui files>` → exit 0
- `pnpm --dir apps/desktop exec eslint <new desktop files>` → exit 0
- `pnpm --dir packages/i18n exec vitest run` → 64 passed, exit 0

Not run (and not claimed): native Windows WebView2 real-mouse verification — correctly noted as NOT RUN in PROGRESS.md and DECISIONS.md.
