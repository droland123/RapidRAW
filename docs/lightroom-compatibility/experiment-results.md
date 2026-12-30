# Lightroom compatibility experiment execution log

## Round 1 — 30 December 2026

This log records the first execution round of `experiment-plan.md`. It is an experiment record, not a production change record. All comparisons use the five proof images `sony_a7_iii_{03,10,15,16,22}` against `proof5_png/lr_neutral/clean`, with:

- RapidRAW `fork/lr-baseline-parity` at `7ec89301` plus the diagnostic hooks saved in `~/.hermes/cache/scratch/experiments/` (the hooks were reverted before this commit; see Artifacts).
- Isolated fake `HOME`, `captureSharpening=0`, `rawPreprocessingColorNr=0`, `lightroomCompatibility=true`, `rawHighlightCompression=2.5`, `enableBaselineExposure=true`, `baselineExposure=0.7`, `removeHotPixels=true`, `tonemapperOverrideEnabled=false`, `defaultRawTonemapper=agx`, `myLenses=[]`.
- `--format png --resize-width 2000`; metrics are pixel-wise mean absolute error across RGB (0–255 scale), exact = all three channels equal, within-10 = max channel difference ≤10. Edge/flat masks are derived from the Lightroom reference's gradient at the 80th percentile.

### E2 — automatic lateral chromatic aberration (TCA-only)

Adjustments changed only `lensCorrectionMode: "auto"` plus `lensDistortionEnabled: false`, `lensVignetteEnabled: false`, `lensTcaAmount: 100`, and `lensTcaEnabled: false/true`. `cameraMatch: false`, `toneMapper: "basic"`, exposure/temperature/tint zero in both arms.

| Arm | Mean MAE | Exact % | Within-10 % |
|---|---:|---:|---:|
| Anchor (only `baselineExposure: true`) | 1.8204 | 1.697 | 96.203 |
| TCA off A | 1.8204 | 1.697 | 96.203 |
| TCA on A | 1.7683 | 1.787 | 96.416 |
| TCA off B | 1.8204 | 1.697 | 96.203 |

Per-image MAE (off → on): 03 `1.562 → 1.4771`; 10 `1.715 → 1.6115`; 15 `2.2743 → 2.2564`; 16 `1.428 → 1.3789`; 22 `2.1225 → 2.1176`.

Controls: anchor vs TCA-off-A pixel difference 0.0 (all five); off-A vs off-B pixel difference 0.0 (all five); TCA-off vs TCA-on differing-pixel MAE 0.1098–0.4457, confirming the profile is active only in the treatment.

Decision: **PASS.** Mean gain 0.0521, all five images improve, exact and within-10 improve, no regression. TCA-only is accepted for subsequent rounds; the earlier report value within-10 `98.757` was a script inconsistency and is corrected to `96.416`.

### E3 — export resampling

First, offline resampling on immutable full-size PNG buffers with the same Pillow implementation for both kernels:

| Arm (TCA off) | Mean MAE | Exact % | Within-10 % | Per-image MAE |
|---|---:|---:|---:|---|
| Direct RapidRAW Lanczos3 | 1.8204 | 1.697 | 96.203 | 03 1.562; 10 1.715; 15 2.2743; 16 1.428; 22 2.1225 |
| Offline Lanczos3 from full | 1.8267 | 1.656 | 96.199 | 03 1.5678; 10 1.7244; 15 2.2789; 16 1.4344; 22 2.128 |
| Offline bicubic (Catmull-Rom) from full | 1.7714 | 1.784 | 96.274 | 03 1.412; 10 1.6622; 15 2.2594; 16 1.4148; 22 2.1086 |

Calibration: direct Lanczos vs offline Lanczos pixel MAE was 0.11198–0.157355, so the offline library/coordinate path is not pixel-identical; the kernel comparison is valid only as an identical-buffer, same-library pair. Offline bicubic improves over offline Lanczos by 0.0553 mean, all five images improve.

Repeated with accepted TCA-on adjustments:

| Arm (TCA on) | Mean MAE | Exact % | Within-10 % | Per-image MAE |
|---|---:|---:|---:|---|
| Direct RapidRAW Lanczos3 | 1.7683 | 1.787 | 96.416 | 03 1.4771; 10 1.6115; 15 2.2564; 16 1.3789; 22 2.1176 |
| Offline Lanczos3 from full | 1.7751 | 1.746 | 96.413 | 03 1.4835; 10 1.6219; 15 2.2612; 16 1.3857; 22 2.1231 |
| Offline bicubic from full | 1.7265 | 1.883 | 96.451 | 03 1.3402; 10 1.5754; 15 2.2439; 16 1.368; 22 2.105 |

Direct Rust `image` filter hook (same full pipeline; TCA on):

| Kernel | Mean MAE | Exact % | Within-10 % | Per-image MAE |
|---|---:|---:|---:|---|
| Lanczos3 | 1.7683 | 1.787 | 96.416 | 03 1.4771; 10 1.6115; 15 2.2564; 16 1.3789; 22 2.1176 |
| CatmullRom (a=−0.5) | 1.7202 | 1.922 | 96.455 | 03 1.3334; 10 1.5681; 15 2.2392; 16 1.361; 22 2.0995 |
| Triangle | 1.7703 | 1.912 | 96.36 | 03 1.3134; 10 1.7675; 15 2.2767; 16 1.3952; 22 2.0985 |

The direct Lanczos3 hook reproduces the E2 TCA-on arm exactly (pixel MAE 0.0 on all five). CatmullRom improves mean MAE by 0.0481 vs direct Lanczos, improves all five images, and improves exact/within-10. Triangle is not a candidate: it regresses image 10 (`1.7675`) and image 15 (`2.2767`). CatmullRom edge/flat MAE ratios are 1.30, 1.46, 1.31, 1.58 and 1.10; mean gradient energy is 0.972 of Lightroom's vs Lanczos's 0.995, consistent with mild softening. Edge/flat details are in `experiments/E3_direct_rust/results.json`.

Decision: **primary bicubic gate PASS; production promotion HOLD.** Mean gain 0.0481, all five improve, no >0.02 regression, exact and within-10 improve. Still outstanding before promotion: preregistered edge-spread width increase ≤10% (gradient energy is not the same metric), border/overshoot measurements, 16-bit diagnostic for double quantization, and validation of ratio-dependent adaptive behavior. Keep CatmullRom as the leading export candidate; do not change the default kernel yet.

### E5 — negative control for `rawHighlightCompression`

Shadowed setting `rawHighlightCompression` at 2.5 vs 0.0 with TCA on. Result: all five images pixel-identical (`MAE 0.0`, `max 0`, `differing 0%`).

Decision: **negative control PASS.** The setting is unused on this path as the plan predicted; changing it cannot support a highlight-recovery claim. The actual recovery-bypass experiment (E5 primary) was not run because it requires a development-stage hook and the plan excludes setting `Finish.camera=None`.

### E1 — DCP LookTable / exposure ordering

Used `RAPIDRAW_DCP_PATH=sony_ilce7m3_adobe_standard.dcp`, `RAPIDRAW_DCP_MODE=full`, TCA off, compatibility ON. Diagnostic hook moved the baseline gain `g=2^0.7=1.6245` into the DCP table stage and disabled the later baseline exposure in the two controlled arms; arm A `g × Look(HSM(P))`, arm B `Look(g × HSM(P))`. All other inputs held fixed.

| Arm | Mean MAE | Exact % | Within-10 % | Per-image MAE |
|---|---:|---:|---:|---|
| Baseline enabled (unmodified `full`) | 3.8465 | 0.529 | 78.37 | 03 4.336; 10 3.0525; 15 3.7648; 16 4.8812; 22 3.1978 |
| g after Look (A) | 3.8465 | 0.528 | 78.369 | 03 4.336; 10 3.0525; 15 3.7649; 16 4.8811; 22 3.1978 |
| g before Look (B) | 3.6189 | 0.635 | 79.414 | 03 4.182; 10 2.8384; 15 3.6973; 16 4.5247; 22 2.8519 |

Parent reproduction: pixel MAE between unmodified `full` and arm A is 0.0176–0.0276 (mean metric rounds equal), so A is a close stage replay rather than bit-exact; the gain is applied in ProPhoto inside the profile vs in the shader after conversion. Treatment B vs A pixel MAE is 0.2028–0.9008, and B improves all five MAE values. Mean gain 0.2276, exact +0.107 pp, within-10 +1.044 pp.

Decision: **ordering effect supported; full DCP path rejected as a production candidate.** LookTable after exposure is directionally better and should be retained in any future correct-stage profile implementation, but `full` remains far worse than the compatibility anchor (`3.6189` vs `1.7202` best current). Do not enable `full` mode, and do not refit compatibility curves to chase it. Matrix/HSM sub-ablations were deferred under the plan's stop/eligibility rule.

### E7 — XMP absolute white-balance probe

Per-image XMP absolute `whiteBalance` targets were taken from the embedded Lightroom XMP: 03 `3250/+4`, 10 `6400/+3`, 15 `5200/+8`, 16 `5750/−3`, 22 `4800/−9`. Relative `temperature`/`tint` stayed zero; TCA-on baseline was otherwise unchanged. This is the output-adaptation sensitivity probe only, not a raw-neutral override.

| Image | XMP K/tint | TCA-on baseline MAE | Absolute probe MAE |
|---|---|---:|---:|
| 03 | 3250/+4 | 1.4771 | 3.3515 |
| 10 | 6400/+3 | 1.6115 | 3.7679 |
| 15 | 5200/+8 | 2.2564 | 4.5324 |
| 16 | 5750/−3 | 1.3789 | 4.8193 |
| 22 | 4800/−9 | 2.1176 | 3.9198 |
| Mean | | 1.7683 | 4.0782 |

Decision: **FAIL / do not use.** Every image gets much worse (mean +2.3099). Lightroom's displayed As Shot Kelvin/tint is not numerically interchangeable with RapidRAW's absolute `whiteBalance` object. The causal raw-neutral test with a separately justified camera neutral and fixed DCP mix remains open.

### E4, E5 primary, E6 — not started

- **E4 (linear ProPhoto/RIMM working space):** not run; requires a separate diagnostic working-space fixture, not a settings toggle or ICC tag change.
- **E5 primary (highlight recovery bypass):** not run; requires a recovery-stage hook in `decode/develop`; the negative control above confirms why the settings slider is not that hook.
- **E6 (standard demosaic):** **stop gate not met.** Best current residual is mean MAE 1.7202 / within-10 96.455% (still above the 1.0 / 99% thresholds), but edge-region MAE is at least 1.5× flat-region MAE on only 1 of 5 images with CatmullRom (16 at 1.58×; 10 is 1.46×). The plan therefore says the residual is not sufficiently edge-dominated to justify demosaic work; report current tolerance/uncertainty and prioritize broad colour/tone and remaining stage invariants.

## Artifacts

- `~/.hermes/cache/scratch/experiments/E2/` — runner, adjustments, anchors, outputs, `results.json`.
- `~/.hermes/cache/scratch/experiments/E3/` — full-size PNGs, offline resampling, `results.json`.
- `~/.hermes/cache/scratch/experiments/E3_tca/` — TCA-on full-size and offline resampling, `results.json`.
- `~/.hermes/cache/scratch/experiments/E3_direct_rust/` — direct filter runs, `results.json`, `run_e3_direct.py`, `resize-filter-hook.patch`.
- `~/.hermes/cache/scratch/experiments/E1/` — stage-order outputs, `results.json`, `dcp-stage-hook.patch`.
- `~/.hermes/cache/scratch/experiments/E5_control/` — compression identity outputs, `results.json`.
- `~/.hermes/cache/scratch/experiments/E7/` — per-image absolute WB adjustments/outputs, `results.json`.

The two diagnostic source hooks were reverted from the working tree after measurement; reapply the saved patches to reproduce E1/E3 direct-filter runs. No production source changes were committed in this round.

## Next round

1. Measure preregistered edge-spread width and 16-bit TIFF delta for E3 CatmullRom; if it passes, promote CatmullRom as a narrowly scoped export change and keep TCA-on as the accepted neutral baseline.
2. Implement E4 as a diagnostic working-basis fixture; first require linear-only invariance, then measure hue-bin error.
3. Implement E5 recovery bypass only with an explicit camera-stage hook and synthetic clipped ramps; keep the unused `rawHighlightCompression` setting untouched for now.
4. Revisit DCP only with a corrected stage implementation and matrix/HSM sub-ablations; the current `full` path is not eligible.
5. Keep E6 closed until the stop gate is revisited with a new accepted baseline.
