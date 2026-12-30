# Codex review goal: Lightroom compatibility layer

Repository: RapidRAW fork, branch `fork/lr-baseline-parity`.

Review the committed Lightroom compatibility layer for correctness, regressions, safety, and parity implications. This is a code review, not a request to implement or edit files. Prioritise concrete defects over style.

## Scope

Focus on the compatibility implementation and its integration points:

- `src-tauri/src/shaders/shader.wgsl`: Lightroom compatibility curve/profile helpers, `lightroom_scene_shoulder`, ordering in `display_transform`, `apply_lightroom_compatibility`, and `output_transform`.
- `src-tauri/src/decode/raw_processing.rs`, `src-tauri/src/decode/dcp.rs`, `src-tauri/src/decode/acr3_tone.rs`, `src-tauri/src/decode/mod.rs`.
- `src-tauri/src/render/color_space.rs`.
- `src-tauri/src/app/launch_request.rs`, `src-tauri/src/export/mod.rs`, `src-tauri/src/app/settings.rs`.
- Frontend setting label and propagation for **Lightroom compatibility layer** (`src/components/panel/SettingsPanel.tsx` and locale files).
- `docs/lightroom-compatibility/README.md`, `rapidraw_lightroom_compatibility_report.md`, and `baseline_compensation_report.md`.

## Known snapshot limits and exclusions

- `dropped_policy` reports 150 files; the relevant source roots `src`, `src-tauri/src`, and `docs` are present and complete. Do not report excluded assets, binaries, generated icons, or `.git` metadata as defects.
- Sanitization replaced credential-shaped tokens with `__REDACTED_*` placeholders in 27 files, including one declaration line in `src-tauri/src/decode/raw_processing.rs`. Treat placeholders as expected snapshot artifacts, not source defects, and do not request secret values.
- Do not review credentials, sign-in, account state, or live settings.
- Ignore unrelated upstream RapidRAW code unless the compatibility layer changed its behaviour.

## Questions to answer

1. Does the compatibility path alter non-raw or compatibility-off output unexpectedly?
2. Are the shader highlight shoulder and compatibility curves ordered and gated correctly? Can they produce NaNs, clipping, or discontinuities?
3. Are DCP/ACR3 profile lookup axes, encodings, and error paths correct? Are ignored env/profile failures handled safely?
4. Do the CLI resize/DCP options and export/preview/thumbnail settings propagation match the documented intent?
5. Does the frontend label/propagation match the backend setting and cache invalidation?
6. Are there any high-confidence parity regressions or test/build hazards introduced by these changes?

For each finding, give: severity, file and line, mechanism, reproduction or evidence, and proposed fix. Mark whether it is proven from the code or speculative. Return a prioritised fix list at the end.
