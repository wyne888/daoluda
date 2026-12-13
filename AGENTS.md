# Project Agent Rules (Minimal Gate)

## Verification Gate (Non-Negotiable)
- Before claiming work is complete, run `.\check.ps1` (or `python "D:/X_WorkSpace/skill&plugin/guard/ci_gate.py" .`) and confirm exit code `0`.
- Fix all `[ERROR]` findings and review `[WARNING]` findings before finishing; use `// guard-ignore: <RULE_ID>` only for justified exceptions.
- End every delivery with 1-2 lines stating what was skipped/unchecked, what needs real-hardware check (touch/hover/safe-area/120Hz/keyboard), and residual risk.

## Engineering & UI Judgment
1. **Smallest Complete Change**: Read callers first; reuse existing components/utilities before adding code or dependencies.
2. **Never Cut**: Input validation, data-loss error handling, security, accessibility, or user-requested behavior.
3. **Root-Cause Debugging**: Trace root cause before editing; after 3 failed fixes, stop and rethink with the user.
4. **No Narration or Excuse Comments**: Make code self-explanatory; delete narration and workaround alibis—fix root causes or encode constraints in types/tests/lints (keep only licenses, public API docs, and proven external limits).
5. **Craft Without Templates**: Ground visuals in the product's job—avoid old purple-blue AI card clichés and cream-serif-terracotta/all-caps-eyebrow defaults.
6. **User-First Microcopy**: Write for end users, not dev reports. Keep buttons `verb + object`, terms consistent, and errors with cause + next step.
7. **Motion & Choreography**: Zero animation on keyboard/100+-per-day actions; <=150ms fade/color on tens-per-day; one entrance per container (no parent slide + child stagger); exits shorter and simultaneous.
8. **Gesture Physics Split**: Track phase writes `transform` 1:1 (no easing/spring/state); release phase uses velocity-seeded spring (dismiss on distance OR velocity, subtle bounce on momentum only, symmetric enter/exit axis).
9. **Flow & Disclosure**: Split multi-step forms/quizzes into focused steps with smooth advance, jumpable missing-field summaries, and pre-submit review; keep 1 primary CTA/screen and tuck low-frequency options into drawers/accordions.
10. **Quantified UX Gate**: On complex interactive UIs, self-audit with `python "D:/X_WorkSpace/skill&plugin/guard/ci_gate.py" --ux-rubric` (target <= 1 failure) covering 7 states, persistence, and control scale.
