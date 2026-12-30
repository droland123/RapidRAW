# RapidRAW vs Lightroom baseline renderer: findings and compensation

Date: 2026-12-30
Scope: 5-image proof set, Sony A7 III ARW, full-resolution 8-bit PNG, decoded-pixel comparison.
Controls held: Lightroom repeat-export A/B = 100% identical on all 5 images; Lightroom baseline export matched its repeat control = 100%; RapidRAW alpha asserted opaque and dropped; no resizing, no JPEG, no colour conversion.

## Bottom line

The baseline renderers are not the same engine. RapidRAW's default raw render is darker than Lightroom and clips highlights/chroma differently. A single global compensation was found that moves the five-image baseline from 0.59% exact / MAE 10.55 to 1.42% exact / MAE 2.48, and moves the Fuji Look profile matches from MAE 10.3-11.6 to 2.4-3.6. It is not 100%, and the remaining error is concentrated in bright saturated highlights where Lightroom applies colour-aware highlight roll-off/desaturation that a 1D per-channel curve cannot reproduce.

## What is different

1. Baseline exposure offset: +0.22 EV consistently.
   - Lightroom's Adobe Standard baseline is consistently brighter than RapidRAW's configured 0.7 EV baseline.
   - Per-image best exposure increase over RapidRAW baseline: 03 +0.18, 10 +0.22, 15 +0.22, 16 +0.22, 22 +0.25 EV.
   - One global value, +0.22 EV, is the best shared offset.
   - This is not a lightroom `.dcp` file that can be copied: Lightroom's Adobe Standard profile is internal, and there are no `.dcp` files in RapidRAW or on the VM. The ARW contains no DNG BaselineExposure tag (50730/50731 absent).

2. Tone response is nonlinear, not a scalar gain.
   - A scalar gain fit made image 03 worse (MAE 6.11 -> 10.70).
   - After +0.22 EV, residual LR-RR by input level showed Lightroom brighter in shadows/midtones (about -4 to -5 at 16-32) and RapidRAW much brighter in highlights (LR-RR about -16/-22 at 224/240), i.e. Lightroom rolls highlights off earlier while RapidRAW holds/clips them.
   - A 16-knot per-channel curve fit removes most of this. Final curves are in `lightroom_baseline_compensation.json`; the strongest compression is at 224 and 240 in green/blue.

3. Colour: RapidRAW is slightly more saturated, especially in blues/purples.
   - Hue-bin residual after exposure+tone fit: blue 210-240 degrees had saturation +0.08; purple 240-300 degrees had hue shifted -11 to -18 degrees and saturation +0.06-0.07.
   - Vibrance -5 (global) reduced mean baseline MAE from 3.018 to 2.766 before the second tone-curve refinement; it is included in the final compensation.

4. Highlight handling is the main irreducible gap.
   - Lightroom's Adobe Standard does colour-aware highlight desaturation/roll-off; RapidRAW's basic curve clips each RGB channel independently.
   - Pixels where RapidRAW reaches 245-255 have MAE 6-11; image 22 has 25% such pixels and 23% of pixels with a 255 channel. At those pixels Lightroom's mean is much less yellow (for image 22: LR mean roughly [255,222,124] where RapidRAW is clipped), i.e. Lightroom desaturates bright yellow highlights; RapidRAW keeps them clipped saturated.
   - A per-channel curve cannot distinguish clipped yellow from clipped white because both map to 255 in the clipped channel; a 3D LUT/model would be needed. A global 3D LUT fit looked better in-sample but failed leave-one-image-out (image 15 held out MAE ~10-12), so it was rejected as overfitting rather than shipped.

5. Secondary renderer differences found in source review.
   - RapidRAW `shader.wgsl` `basic_raw_curve` omits the final `srgb.decode` that `render/hdr.rs` `basic_raw_display` applies. This CPU/GPU divergence is real and worth fixing, though it is not the dominant baseline gap.
   - RapidRAW applies capture sharpening 100 + raw colour NR 0.5 by default; blurring RapidRAW slightly reduced MAE, so some residual high-frequency difference is sharpening/noise reduction, not tone.
   - AGX tone mapper was tested at best +0.10 EV: image 03 MAE 3.59, five-image mean 4.56, worse than the compensation. Camera match was worse (5.54 basic / 5.31 AGX on image 03).

## Compensation artifact

`lightroom_baseline_compensation.json` contains:

- `"baselineExposure": true`
- `"exposure": 0.22`
- `"vibrance": -5`
- 16-knot per-channel curves (luma identity), with R/G/B knots from 0 to 255

This is applied as adjustments on top of RapidRAW's baseline. For profile tests the profile's Look `.cube` is set through `lutPath` with `lutIntensity: 100`; the compensation is applied before the LUT.

## Measured results (5 images, 8-bit decoded PNG)

Baseline:
- Before: mean exact 0.5926%, MAE 10.5544, within-10 47.54%
- After final compensation: mean exact 1.416%, MAE 2.482, within-1 50.16%, within-10 96.90%

Fuji Look profiles (Lightroom LookTable cubes regenerated with RapidRAW's own baker, same compensation + LUT):

| Profile | Before exact / MAE | After exact / MAE | After within-10 |
|---|---:|---:|---:|
| Fujifilm Velvia | 3.492% / 10.827 | 4.379% / 3.637 | 92.55% |
| Fujifilm Classic Chrome | 2.474% / 11.593 | 4.325% / 2.535 | 96.35% |
| Fujifilm ETERNA | 0.670% / 10.300 | 2.740% / 2.434 | 96.49% |

Per-image baseline MAE after compensation: 03 2.507, 10 2.279, 15 2.501, 16 1.611, 22 3.512. Image 22 remains the worst because it is the highlight-heavy frame.

## Sony to Leica caveat

Sony To Leica V1 [Meshna] is not a pure Look-table profile; its XMP/develop stack also carries a full slider stack (blacks -24, contrast +12, highlights -47, shadows -28, HSL, split toning, luma curve, vibrance +25, saturation -8) plus a LookTable. Its earlier RapidRAW test omitted `baselineExposure: true` and used exposure +0.5 to compensate for the missing 0.7 EV baseline; with baseline correctly enabled, exposure should be about -0.20 EV before compensation. Generic baseline compensation curves applied to that full stack made image 03/image 22 worse (MAE 5.72/11.73) than the baseline-corrected stack without the extra curves (5.03/9.83). Treat it separately: fix its baseline exposure semantics first, then re-fit its own adjustments/look stack.

## Not done / decision needed

- No existing RapidRAW preset library or user settings file was modified. The compensation is a tested adjustment artifact, not yet baked into RapidRAW's import path or defaults.
- To apply "offset all profiles" in the app, the clean next step is to add this compensation in the Lightroom XMP/Look import path (preset_converter/presets) or into baked Look profiles, with the same composition used here. Existing saved presets should only be migrated after backup and after deciding whether non-Look/full-slider presets get curves or only the +0.22 EV part.
- 100% pixel identity was not reached. Current evidence says the remaining gap is dominated by Lightroom's colour-aware highlight roll-off and a 3D camera profile, not by a simple exposure/tone offset. If the target is truly 100% exact, the next architectural step is a 3D profile/LUT calibration or implementing Adobe-like highlight desaturation, not more 1D curve fitting.

Artifacts in this folder:
- `lightroom_baseline_compensation.json`
- `fujifilm-velvia_compensated.json`
- `fujifilm-classic-chrome_compensated.json`
- `fujifilm-eterna_compensated.json`
- `results.json`
- `baseline_compensation_report.md` (this file)
