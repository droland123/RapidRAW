# RapidRAW Lightroom compatibility layer

## Scope

Implemented in the user's RapidRAW fork (`droland123/RapidRAW`), local branch `fork/lr-baseline-parity`.

The setting is labelled exactly **Lightroom compatibility layer** and lives in Settings -> Processing -> Preprocessing. It is off by default, so ordinary RapidRAW behaviour is unchanged until enabled.

## Why the rendering engine differed from Lightroom

Measured on the five Sony A7 III proof images against the Lightroom Classic baseline exports:

1. **Baseline exposure**: RapidRAW's configured 0.7 EV baseline is about 0.22 EV darker than Lightroom's Adobe Standard baseline on this camera. A scalar exposure gain alone made the match worse because the remaining difference is nonlinear.
2. **Tone response**: RapidRAW's basic raw display curve (gamma 1.1, contrast mix 0.75) does not reproduce Lightroom's channel response. A 16-knot per-channel curve plus vibrance -5 closes most of the midtone/shadow gap.
3. **Highlights**: RapidRAW clips each channel at 255 while Lightroom keeps green/blue headroom and desaturates bright saturated colours. The existing Highlights, Whites and Shadows sliders all made image 22 worse; this is a colour-aware highlight profile difference, not a slider problem.
4. **Hue**: after the curve compensation, purple/violet hues (240-270 degrees) remain shifted by roughly -10 to -13 degrees. This is the main reason the result is not 100% pixel-exact.

Earlier repeat-export control: Lightroom's own two exports are 100% identical at 8-bit, so the residual is not export noise.

## Implementation

- `AppSettings.lightroom_compatibility: bool` (JSON `lightroomCompatibility`, default `false`).
- `RenderOptions.lightroom_compatibility` propagates the setting to preview, thumbnail and export rendering.
- In compatibility mode, for raw files without camera match enabled:
  - baseline exposure gets the measured +0.275 EV display-transform scale offset (equivalent to the tested +0.22 EV adjustment after RapidRAW's 0.8 exposure scale),
  - vibrance gets -0.05 (equivalent to -5),
  - a hard-coded 16-knot per-channel curve is applied in the WGSL shader after user global curves and before masks/LUTs.
- The compatibility flag reuses the existing unused `_pad_lut5` uniform slot, renamed `lightroom_compatibility`, so the uniform layout is unchanged.
- The frontend adds the toggle and clears image caches when it changes.
- English label and description were added to all 21 locale files.

## Validation (five proof images, 8-bit PNG)

Baseline adjustment (`proof5_png/adjustments/baseline.json`):

| Mode | Mean MAE | Mean exact pixels | Per-image MAE (03, 10, 15, 16, 22) |
|---|---:|---:|---|
| Compatibility off | 10.5544 | 0.5926% | 6.112, 9.939, 10.740, 13.573, 12.409 |
| Compatibility on | 2.482 | 1.42% | 2.507, 2.279, 2.501, 1.611, 3.512 |

Fuji LUT profiles with compatibility on:

| Profile | Mean MAE | Mean exact pixels |
|---|---:|---:|
| fujifilm-velvia | 3.637 | 4.38% |
| fujifilm-classic-chrome | 2.535 | 4.33% |
| fujifilm-eterna | 2.434 | 2.74% |

The compatibility output reproduces the previously measured curve3 compensation result (mean MAE 2.482) through the application renderer rather than an adjustment JSON.

## Checks run

- `cargo build --bin RapidRAW` passed.
- `npx tsc --noEmit` passed.
- `npm run build` passed.
- `npm run i18n:runtime-check` passed.
- Headless exports with the setting off and on were compared pixel-for-pixel against the Lightroom baseline references.
- User `settings.json` was restored byte-for-byte after testing.

## Remaining gap to 100%

The emulation is not pixel-identical. The remaining error is dominated by bright saturated highlights and purple hue shifts; closing it likely needs a colour-aware 3D Lightroom/Adobe Standard profile or highlight roll-off model rather than 1D curves.

## 30 December update — compatibility engine status

- Initial RapidRAW engine: untouched. Only the **Lightroom compatibility layer** code path was changed.
- Compatibility ON baseline remains mean MAE 2.482 / exact 1.42% / within-10 96.90% (5 proof images); OFF is 10.5544 / 0.5926%. This is still not parity.
- Lightroom baseline XMP settings were read from the exported PNGs: Adobe Standard, ProcessVersion 15.4, all tone/HSL/curve sliders at defaults, identity tone curves, Sharpness 40, SharpenRadius +1.0, SharpenDetail 25, LuminanceSmoothing 0, ColorNoiseReduction 25, output sharpening off. The VM's `Sony ILCE-7M3 Adobe Standard.dcp` is byte-identical to the local copy (md5 48ed3fea5ac66b3e7af3ab30e264df80).
- RapidRAW output is smoother than Lightroom on all five images (gradient energy lower), but applying unsharp mask to RapidRAW (sigma 0.5–2.0, amount 0.25–1.5) does not lower MAE; blurring both equally at radius 8 lowers MAE substantially. The residual is broad tonal/luma and chroma, not a sharpening/detail mismatch.
- Prototype Adobe Standard DCP application in Python does not generalize: raw-only MAE 3.30 on image 03; HSM variants 4.17–4.74; scene-linear testing 3.11 vs 7.78–7.93. LookTable alone is roughly neutral (3.036–3.061 vs 3.138 in a 33³ LUT test). Fitted 3D LUT, 1D log tone, affine, polynomial, joint tone+matrix and HSV correction models all fail leave-one-out validation; they overfit or have mutually inconsistent folds.
- XMP LookTable format was re-verified from a real 36×16×16 table: the XMP blob stores **value outer, hue middle, saturation inner**, and each cell is **(sat_scale, val_scale, hue_shift_degrees)**. At saturation 0 the middle value is exactly 1.0 and the third varies in degrees. DCP `ProfileLookTableData` uses the same axis order ([value][hue][saturation], saturation fastest) but the cell triple is **(hue_shift, sat_scale, val_scale)**. Commits `d7bdc24e` (wrong DNG-style axis change) and `357a354e` (restores XMP axis order + fixes channel order) are on `fork/lr-baseline-parity`; the corrected Sony LookTable cube is in `~/.hermes/cache/scratch/rebaked_cubes3/2412f65eb7259910.cube`; the old proof5 Sony cube is stale and should be replaced only when per-profile testing resumes. The three Fujifilm RGBTable cubes are byte-unchanged.
- No further per-profile testing was performed after this correction, per the instruction to reach baseline parity first.

## Reverse-engineering findings (30 December)

- `CameraRaw.lrtoolkit/.../CameraRaw` is a universal dylib; the thinned arm64 slice is 141 MB (sha256 58bc9796…ebb631), `__text` is 35.8 MB, and it exports only 13 symbols. Embedded source paths (`/Users/slbuilds/jenkins/.../release/16.1/lr-mac-inst/acr/camera_raw/cr_sdk/source/`) identify it as Lightroom Classic 16.1's Camera Raw SDK. The renderer is mostly anonymous internal code, so stage names and embedded tables are the useful entry points.
- 179 unique `cr_stage_*` identifiers are present, including `cr_stage_ABCtoRGB_local`/`cr_stage_ABCDtoRGB_local_*` (camera matrix + WB), `cr_stage_bayer_balance3`, `cr_stage_bayer_core3`, `cr_stage_bayer_hot_pixel_pair`, `cr_stage_cnn_bayer_preprocess`, `cr_stage_cnn_bayer_naive_demosaic`, `cr_stage_cnn_xtrans_naive_demosaic`, `cr_stage_fuji_exr_hr_demosaic`, `cr_stage_rgb_tone`, `cr_stage_rgb_curve`, `cr_stage_rgb_table`, `cr_stage_matrix3by3`, `cr_stage_color_table`, `cr_stage_exposure`, `cr_stage_denoise`, `cr_stage_sharpen_3`, `cr_stage_sharpen_3_local`, `cr_stage_output_sharpen`, `cr_stage_linear_to_nonlinear_overrange`, `cr_stage_simple_tone_map` and `cr_stage_gamut_warning`. Demosaic-related strings also reference an OpenCV 4.3.0 `cv::demosaicing` path and a CNN model `cvformer-multidemosaic-wcs-2node-finetune-20260909-1707-step-00300000-512-fp16`; this proves the capability is in the binary, not yet that it is the default path for these exports.
- The ACR3 default RGB tone table was recovered exactly: 1025 float32 forward values at 0x8597f24 and 1025 inverse values at 0x8598f28 match the DNG SDK `dng_tone_curve_acr3_default` forward/inverse tables byte-for-byte (max abs diff 0.0). The evaluator at 0xefb1c0 multiplies by 1024, truncates to an index clamped to 0…1023, and linearly interpolates `table[i]`/`table[i+1]`, with branch handling for negatives and a clamp flag. This is direct proof Lightroom 16.1 uses the ACR3 hue-preserving RGBTone, not three independent per-channel curves.
- `cr_stage_rgb_tone::Initialize` (0x9a4b00) contains the Luma-mode error and sRGB-log split diagnostics; `cr_color_stages.cpp` owns `PrecomputeLookTable`, skipped when the profile or look table has a non-linear encoding. The pipeline order matches the DNG SDK reference: camera matrix/WB → HueSatMap → exposure → LookTable → RGBTone → final space → encode gamma.
- Lightroom's highlight rendering is colour-aware: in the 208–224 luma band compatibility-ON clips 50.4% of pixels to 255 versus 26.4% in Lightroom, and in 240–256 it clips 87.2% versus 9.7%. Mean ON values are [250, 245, 147] versus Lightroom [248.5, 231, 162] in the 208–224 band (R/G too high, B too low). The current compatibility function clamps to `display_peak` before applying its curves, so it cannot preserve or roll off this highlight headroom; a post-curve RGBTone shoulder only moved sample MAE 2.487 → 2.465, confirming the information is already lost.
- The gap remains even after equal-blur: blurring both images at radius 8 gives mean MAE about 1.80 (from 2.482), so roughly a quarter is fine spatial rendering (demosaic/denoise/detail) and the rest is broad colour/tone. Unsharp masking and capture sharpening changes do not help.

### Open-source comparison

- darktable FAQ: DCP camera profiles are not supported (ICC only, "unlikely to change"), and it cannot import edits or presets from other programs; recommends RawTherapee or ART. So darktable has not solved this compatibility problem.
- RawTherapee `rtengine/dcp.cc` is a full DCP implementation: `hsdApply` is documented "Ported from Adobe's reference implementation"; it applies the HueSatMap, exposure, LookTable and then `AdobeToneCurve` (`curves.h`, `RGBTone` uses the same hue-preserving max/min interpolation as DNG `RefBaselineRGBTone`). RawTherapee exposes the LookTable as a separate toggle. This confirms both the pipeline order and the cell/axis conventions now used by RapidRAW's XMP LookTable baker.
- Third-party camicc comparisons put darktable with a converted DCP at ~4.1 mean diff versus Lightroom and RawTherapee default at ~11.4; even a DCP-capable pipeline is not at pixel parity. LibRaw does not replicate Adobe's rendering engine.
- Consequence for RapidRAW: the compatibility layer already does the only thing a display-referred 1D stage can do well. Reaching 100% needs a raw-stage profile path (camera matrix, HueSatMap, LookTable, ACR3 RGBTone, proper highlight headroom) rather than another fitted display curve.

### Conclusion for analysis

100% pixel parity was not reached. The remaining gap cannot be closed by the current display-referred 1D compatibility curves; a faithful Lightroom raw pipeline would require matching Lightroom's demosaic, colour-noise reduction, sharpening and Adobe Standard profile pipeline before the display transform. Further work should either port/validate the DCP pipeline at the correct raw stage (with a reliable raw input) or accept a defined tolerance and proceed to per-profile verification.

- Prototype DCP application in the display/scene path still does not generalize; a Python `lookup_table_correct` helper used [hue][sat][val] indexing for DCP tables, which is wrong for DCP (`[value][hue][sat]`, saturation fastest); HSM-only tests (val divisions = 1) were unaffected and still worsened MAE, so the conclusion stands, but any future DCP prototype must use the RawTherapee/DNG axis order.

## 30 December — three raw-stage DCP implementation options tested

Implemented a DCP reader (`src-tauri/src/decode/dcp.rs`) that inverts the XYZ→camera ForwardMatrix2, decodes the Sony Adobe Standard HueSatMap and LookTable in `[value][hue][sat]` order, and applies them in ProPhoto-linear HSV. Three options were tested on the five proof images, compatibility layer ON, baseline adjustment `{"baselineExposure": true}`:

| Option | Pipeline | Mean MAE | Mean exact | Per-image MAE (03, 10, 15, 16, 22) |
|---|---|---:|---:|---|
| 1 — DCP matrix only | ForwardMatrix2 inverse at raw stage + existing compatibility curves | 7.485 | 4.44% | 6.750, 5.208, 7.977, 7.632, 9.859 |
| 2 — DCP matrix + HSM + LookTable | Full DCP profile tables + existing compatibility curves | 4.362 | 7.03% | 4.463, 3.473, 4.725, 4.705, 4.443 |
| 3 — DCP full + ACR3 RGB tone | Full DCP profile + extracted ACR3 hue-preserving tone replacing compatibility curves | 31.775 | 0.41% | 30.023, 35.205, 32.663, 34.413, 26.573 |
| Baseline compatibility layer | Existing display-referred compatibility curves | 2.482 | 1.42% | 2.507, 2.279, 2.501, 1.611, 3.512 |

Option 3 was also tested with its first display mapping (linear→sRGB after tone), giving 19.540 on image 03 before the clamp variant above; both were far worse. **Best of the three raw-stage options is Option 2 (mean MAE 4.362)**, and it still does not beat the existing compatibility layer (2.482). Raw-stage DCP is therefore not promoted; the compatibility layer remains the active path and the experimental code is inert unless `RAPIDRAW_DCP_PATH` is set. This confirms the earlier conclusion: without matching Lightroom's demosaic/denoise/sharpening and exact raw-stage normalization, DCP tables alone cannot reach parity.

## 30 December — direct RawTherapee DCP port tested

Ported RawTherapee's `DCPProfile::makeXyzCam` and `apply` path directly into `src-tauri/src/decode/dcp.rs`: parse both `ColorMatrix1/2` and `ForwardMatrix1/2`, derive the dual-illuminant mix with RawTherapee's `xyCoordToTemperature` (Sony illuminants 17 → 2850 K and 21 → D65 6500 K), iterate `neutralToXy`, build the XYZ-to-camera matrix with the ForwardMatrix + white diagonal, convert through sRGB normalization to camera→XYZ, then camera→ProPhoto (inverse ProPhoto matrix) and ProPhoto→Rec2020 working. A gain matrix converts RapidRAW's raw camera values into the white-balanced input RawTherapee's matrix expects. HueSatMap and LookTable are applied in ProPhoto HSV, with the existing compatibility layer ON, same five proof images and `{"baselineExposure": true}`.

| Mode | Pipeline | Mean MAE | Mean exact | Within-10 | Per-image MAE (03, 10, 15, 16, 22) |
|---|---|---:|---:|---:|---|
| `rtm` — RawTherapee matrix only | makeXyzCam matrix, no DCP tables | 6.306 | 0.43% | 64.22% | 4.854, 4.712, 7.500, 5.996, 8.470 |
| `rt` — RawTherapee matrix + HSM + LookTable | full `apply` path with tables | 7.493 | 0.10% | 35.41% | 4.918, 7.039, 8.088, 9.075, 8.344 |

The direct RawTherapee port produces sane colors after fixing the ProPhoto matrix direction (using `PRO_PHOTO_RGB.to_xyz().inverse()` for XYZ→ProPhoto; earlier raw values were 18.9 and ~4.85 on image 03 before the five-image sweep). It still does not beat the existing compatibility layer (2.482) or Option 2 (4.362), and its tables degrade the match across the set. Not promoted; gated behind `RAPIDRAW_DCP_PATH` + `RAPIDRAW_DCP_MODE=rt` (or `rtm`). All experimental code remains uncommitted, and the active compatibility-layer baseline is unchanged.

## 30 December — compatibility-layer optimization loop

Residual analysis on the five proof images showed the baseline error is dominated by highlights: on image 22 the 192–224 luma band had mean bias G +13.9 / B −14.6, on 03 G +9.2, and on 15 G +7.4 / B −5.4. Midtone biases were small and inconsistent between images, so global 1D curve changes were tested and rejected by leave-one-out validation:

- Per-channel 1D polynomial correction (degrees 2–4) fit on all five: best fit 2.395, leave-one-out mean 2.61 (baseline 2.45 on the same downsampled set) — rejected.
- Global 3×3 affine/matrix color correction: fit-all 2.40/2.39, leave-one-out 2.83/2.77 — rejected.
- Color-aware highlight roll-off + desaturation fit on four images and validated on the fifth: the model adds `w * (a_c*(x_c - 1) + d_c*(luma - x_c))` after the compatibility curves, with `w = smoothstep(0.80, 1.0, luma)` and coefficients R `(0.939, 0.128)`, G `(0.576, 2.366)`, B `(0.840, 1.124)`. Downsampled fit 2.196, leave-one-out 2.294 (baseline 2.453); all five folds improved except the tiny 03 regression. Implemented in `apply_lightroom_compatibility` in `shader.wgsl`, with the corrected channels clamped to 0–1.
- Headroom test: removing the pre-curve `display_peak` clamp produced byte-identical results (MAE 2.234), so the original clamp was kept.

Full-resolution validation after rebuild (same five proof images, `{"baselineExposure": true}`):

| Mode | Mean MAE | Mean exact | Mean within-10 (max channel ≤10) | Per-image MAE (03, 10, 15, 16, 22) |
|---|---:|---:|---:|---|
| Compatibility layer before | 2.482 | 1.42% | 93.42% | 2.507, 2.279, 2.501, 1.611, 3.512 |
| Compatibility layer + highlight roll-off | 2.234 | 1.43% | 95.22% | 2.512, 2.216, 2.469, 1.610, 2.362 |

Improvement is 0.248 MAE (10.0% lower); image 22 accounts for most of it. Exact-pixel parity remains far off and the purple/other chroma residual is still present. The repeatable evaluator is `~/.hermes/cache/scratch/benchmark_compat.py`.

## 30 December — how the fit works, further passes, and post-edit settings

The compatibility-layer fit is ordinary least squares on image features, not a per-pixel lookup table: residuals `(Lightroom − RapidRAW)` are measured in sRGB/8-bit, multiplied by a luminance highlight weight, and regressed onto per-channel colour features with leave-one-image-out validation before the coefficients are hard-coded into the shader. That is why the highlight model generalised while the broader models did not. Ridge-regularised degree-1/2/3 RGB polynomials fitted on the same five images reached 2.16/2.00/1.90 on the training set but had leave-one-out means of 2.35/2.34/2.30 against the 2.20 downsampled baseline — rejected as overfitting. A global affine colour fit had leave-one-out 2.37–2.83 — also rejected.

The post-edit test takes the baseline export, perturbs each RapidRAW slider by one step in both directions, treats the resulting pixel change as a local linear sensitivity, and solves a ridge least-squares problem for the adjustment deltas. A line search (1.0/0.5/0.25 damping) checks the actual render, and a second pass is run from the result. Sliders tested: exposure, contrast, highlights, shadows, whites, blacks, vibrance, saturation, temperature, tint. This is the same linear-regression idea applied to editing controls rather than shader features.

Exact pixel match is low largely because "exact" means all three 8-bit channels equal at every pixel. Against the Lightroom baseline, the compatibility output is within 1 level for 19.4% of pixels, within 2 for 42.8%, within 3 for 61.2%, within 10 for 95.2%, and within 20 for 99.3%, but exact for only 1.43%. The residual is concentrated in high-frequency detail (top-10% gradient pixels MAE 3.33 vs 2.11 in flat areas; 2×2 blurring lowers MAE from 2.234 to 1.966) and in highlight clipping: image 10 has RapidRAW clipping 4.0% of red pixels versus 0.25% in Lightroom, image 15 red 3.29% vs 1.45%, and image 22 red 22.8% vs 18.8%. Image 15/22 blue-channel MAE is 3.84/3.47. Those differences point to the remaining profile/tone/highlight-preservation mismatch and demosaic/detail handling, not a single global colour offset.

Post-edit validation (all settings are relative to `{"baselineExposure": true}` with the compatibility layer on; the full machine-readable log is `post_edit_settings.json` in this directory):

| Image | Baseline MAE | Post-edit MAE | Exact | Within-10 | Final settings that were off |
|---|---:|---:|---:|---:|---|
| 03 | 2.512 | 2.330 | 1.16% | 97.74% | exposure +0.04, contrast −5.49, highlights +5.78, shadows −1.11, whites −23.07, blacks −3.37, vibrance +4.44, saturation −9.03, temperature +3.85, tint −0.45 |
| 10 | 2.216 | 1.850 | 5.96% | 96.73% | exposure −0.03, contrast +7.21, highlights +2.71, shadows +6.87, whites −10.47, blacks −0.51, vibrance +3.38, saturation −12.57, temperature +3.25, tint +0.66 |
| 15 | 2.469 | 2.302 | 1.10% | 92.15% | exposure −0.00, contrast +1.17, highlights +0.41, shadows −0.13, whites −1.55, blacks −0.70, vibrance +6.10, saturation −5.86, temperature +0.55, tint −0.66 |
| 16 | 1.610 | 1.269 | 3.63% | 99.25% | exposure +0.00, contrast +0.50, highlights +0.72, shadows −0.20, whites −2.65, blacks −2.79, vibrance −2.54, saturation −4.40, temperature +0.67, tint −1.39 |
| 22 | 2.362 | 2.020 | 1.78% | 93.70% | exposure +0.03, contrast +10.33, highlights −4.48, shadows +5.40, whites −6.41, blacks +2.78, vibrance +5.23, saturation −7.49, temperature +2.72, tint +0.32 |

One pass reached mean MAE 1.964; the second pass reached 1.954 (from 2.234). There were three consistent directions across all five images: saturation was reduced by 4.4–12.6, temperature increased by 0.6–3.9, and whites decreased by 1.6–23.1. Exposure stayed near zero (−0.03 to +0.04). Contrast, highlights, shadows and vibrance were image-dependent. Applying the average settings globally was tested and made the set worse (mean 2.308 vs 2.234), so these per-image corrections are diagnostic, not a safe global override.

The remaining post-edit gap is still dominated by image 15/22 and by the non-global detail/clipping effects above; exact pixel parity would require matching Lightroom's profile and detail rendering rather than further global slider fitting.


## 30 December — test-harness audit: why exact parity is blocked

The blocker is partly a test-design error, not a fitting-loop failure.

- The Lightroom reference PNGs are not detail-neutral. Their embedded XMP has `crs:Sharpness="40"`, `crs:SharpenRadius="+1.0"`, `crs:SharpenDetail="25"`, `crs:ColorNoiseReduction="25"`, `crs:ColorNoiseReductionDetail="50"`, `crs:ColorNoiseReductionSmoothness="50"` and `LuminanceSmoothing="0"`, with `CameraProfile="Adobe Standard"` and all tone sliders at zero. The export plugins only call `applyDevelopSettings({ CameraProfile = 'Adobe Standard', Look = {} })`; they never reset sharpening or colour noise reduction. So "baseline" Lightroom still applies Lightroom's default sharpening and colour noise reduction.
- The RapidRAW baseline is likewise not detail-neutral: `captureSharpening = 100.0` and `rawPreprocessingColorNr = 0.5` are RapidRAW defaults, with its own capture-sharpening and colour-NR algorithms. Matching slider values (40 vs 100, 25 vs 0.5) is not defined across the two apps.
- Controlled check (isolated fake `HOME`, live settings untouched), image 03: setting RapidRAW `captureSharpening = 0` and `rawPreprocessingColorNr = 0` raises MAE from 2.512 to 4.565 and drops within-10 from ~96% to 75.97%. That proves the metric is strongly sensitive to detail preprocessing; turning it off is not the fix, but it shows the current baseline compares different preprocessing stacks and the compatibility fit is partly compensating for that.
- Both files are 6000×4000, 8-bit, sRGB (Lightroom RGB colortype 2, RapidRAW RGBA colortype 6 with opaque alpha); dimensions and bit depth are not the cause. Repeated Lightroom exports are byte-identical, so the reference is deterministic; the gap is real processing difference.
- Even with matched preprocessing, "100% match" defined as all three 8-bit channels equal at every one of 24 million pixels is not achievable across two independent raw engines unless RapidRAW implements the same demosaic, sharpening, colour-NR and Adobe profile algorithms as Lightroom/ACR. A corrected test should either (a) re-export Lightroom with `Sharpness = 0`, `ColorNoiseReduction = 0`, `LuminanceSmoothing = 0`, output sharpening off, and RapidRAW with `captureSharpening = 0`, `rawPreprocessingColorNr = 0`, to isolate colour/tone parity, and accept a tolerance-based match (e.g. max-channel difference ≤ N or ΔE), or (b) explicitly treat detail/NR/demosaic parity as a separate requirement and port/match those stages.

Conclusion: the loop cannot close the remaining gap because the test compares different preprocessing stacks and uses an exact-equality criterion on a different raw renderer. Fix the baseline comparison before more optimization iterations.

## 30 December — post-review retest

The Lightroom detail-neutral exports (`Sharpness=0`, `ColorNoiseReduction=0`, `LuminanceSmoothing=0`) were verified byte-identical to the active `proof5_png/lr_neutral/clean` baseline, and RapidRAW was compared with `captureSharpening=0`, `rawPreprocessingColorNr=0`, and compatibility ON (`--resize-width 2000`, 8-bit PNG):

| Test | Mean MAE | Mean exact | Within-10 |
|---|---:|---:|---:|
| Compatibility ON (current) | 1.8204 | 1.697% | 96.203% |
| Compatibility OFF | 10.4392 | 0.426% | 38.148% |

Per-image compatibility ON MAE: 03 `1.562`, 10 `1.715`, 15 `2.2743`, 16 `1.428`, 22 `2.1225`. The detail-neutral/clean-baseline comparison is now the active reference.

Retesting the experimental raw-stage DCP modes after the Codex review fixes changed the ranking but did not beat the compatibility layer:

| DCP mode | Before fixes | After fixes |
|---|---:|---:|
| `matrix` | 7.485 | 7.2804 |
| `full` | 4.362 | 3.8465 |
| `acr` | 31.775 | 31.7743 |
| `rtm` | 6.306 | 6.0739 |
| `rt` | 7.493 | 2.3661 |

The `rt` path improved from 7.493 to 2.3661 following the D65→D50 and dual-HueSatMap fixes, but remains worse than compatibility ON (1.8204). `rt` with compatibility OFF is 10.3332, and forcing the AgX override is 5.9849, so the result is not caused by a tonemapper mismatch. One remaining RT capture-matrix path was fixed (`camera_to_working.capture_matrix()` used for `Capture.camera`); the change is committed as `b7be8250`.

Global slider checks against the clean baseline (all applied uniformly to the five images) did not produce a robust improvement: one-variable changes regressed the mean (`saturation -8`: 2.2184, `temperature +2`: 1.8698, `whites -8`: 1.9085, `vibrance +3`: 1.9823), while a combined diagnostic candidate reached 1.6983 but made images 15 and 22 worse, so it is not promoted. Per-image optimizer passes still reach roughly 0.94–2.00 MAE but remain image-dependent and are diagnostic only.

## 30 December — external research: missing variables

Question reviewed: are there additional variables not implemented in RapidRAW that account for the remaining distinction? Sources: the DNG 1.7.1 specification, Adobe's highlight-recovery white paper, Adobe's lens-profile support page, Adobe's Enhance/Raw Details page, the Lightroom RGB space article, and an Adobe Community resampling thread, cross-checked against the five proof XMP files and the current RapidRAW source.

### What Lightroom does that the proof test reflects

- **Adobe Standard profile stage.** The Lightroom XMP names `CameraProfile="Adobe Standard"`. The Sony ILCE-7M3 Adobe Standard DCP contains dual ColorMatrix/ForwardMatrix sets, a 90×30×1 ProfileHueSatMap, and a 36×8×16 ProfileLookTable. DNG specifies that the HueSatMap is applied after camera colours are converted to XYZ D50 and then linear ProPhoto/RIMM RGB, and that the ProfileLookTable is applied later in the pipe, after exposure compensation and before the tone curve; ForwardMatrix is interpolated from the calibration illuminants. Lightroom applies that profile before the compatibility-layer stage RapidRAW emulates `[1]`.
- **Built-in lateral chromatic aberration.** Adobe documents automatic built-in lens correction for several camera families, and the Lightroom proof XMP records `aux:LateralChromaticAberrationCorrectionAlreadyApplied="True"` even though `crs:LensProfileEnable="0"`, `crs:AutoLateralCA="0"`, and distortion/vignette correction tags are absent `[3]`.
- **Working space.** Lightroom's internal processing space uses ProPhoto RGB primaries with a linear (1.0) gamma, not ProPhoto's normal 1.8 gamma; the sRGB-TRC "Melissa RGB" space is the display/histogram encoding `[5]`. RapidRAW's working space is linear Rec.2020.
- **Highlight recovery and process rendering.** Adobe's white paper states that Camera Raw uses unclipped channels when one or two channels clip instead of stopping at the clipped value `[2]`. The proof XMP uses `ProcessVersion="15.4"`; Adobe does not publish the complete current-process rendering or highlight-recovery formulas.
- **Demosaic and detail.** RapidRAW uses RCD for Bayer files (Markesteijn for X-Trans). The DNG specification leaves demosaic reader-specific, noting that ChromaBlurRadius defaults are optimized for the reader's own demosaic `[1]`. Adobe's documented raw-detail enhancement (Raw Details, formerly Enhance Details) is an optional machine-learning feature, not a published description of Lightroom's standard demosaic `[4]`.
- **Export resampling.** Lightroom/ACR uses an adaptive hybrid bicubic resampler whose parameters vary with the size ratio; the Adobe Community description says it interpolates between bicubic and bicubic sharper for downsampling `[6]`. RapidRAW's `--resize-width` path uses Lanczos3.

### Missing or incomplete variables

| Variable | State in RapidRAW | Evidence / measured effect | Verdict |
|---|---|---|---|
| Adobe Standard profile (HSM, LookTable, dual-illuminant matrices) with correct stage order | Compatibility path substitutes fitted curves; DCP path is incomplete: `full` uses inferred ForwardMatrix2 only and applies LookTable before baseline exposure; `rt` mixes the matrices but is experimental | DNG ordering `[1]`; parsed DCP; DCP-mode retest: `full` 3.8465, `rt` 2.3661 vs compatibility 1.8204 | Incomplete, likely affects hue/saturation; causality not isolated |
| Lightroom's automatic lateral CA from the Sony built-in profile | Not enabled in the neutral baseline; full auto lens correction is much worse | TCA-only on all five: mean MAE 1.8204→1.7683, within-10 96.203→96.416, exact 1.697→1.787; every image improves | Verified missing variable; adopt TCA-only, not full correction |
| Adaptive bicubic export resize | Lanczos3 (RapidRAW path) | Image 03: RR direct 1.4771; full-res then Lanczos 1.4835, bilinear 1.319, bicubic 1.3402, nearest 2.9531 | Verified on 03; likely ~0.1–0.2 MAE on this comparison; implement and test all five |
| Linear ProPhoto/RIMM working space | Linear Rec.2020 | External space documented `[5]`; no ablation yet | Unverified; test because hue residuals are in cyan/blue/green |
| Adobe standard demosaic | RCD | Demosaic is reader-specific `[1]`; optional Raw Details is separate `[4]` | Unverified; likely small after 3× downscale, but nonzero at edges |
| Adobe highlight recovery and ProcessVersion 15.4 rendering | Fixed compatibility curves, `rawHighlightCompression=2.5`, shoulder 0.17 | Highlight use of unclipped channels `[2]`; residual is concentrated in highlights | Unverified; test with synthetic ramps and ablations |
| As-shot white-balance interpretation / dual-illuminant neutral | Raw-derived neutral; DCP dual-illuminant blend only in `rt` | XMP `Temperature=3250`, `Tint=+4`, `WhiteBalance=As Shot`; profile has illuminants 17/21 | Unverified; test separately from exposure/profile |
| DNG-only ProfileGainTableMap, ProfileToneCurve, opcodes | Not all staged | DNG specifies them `[1]`, but the Sony Adobe Standard DCP has no ProfileToneCurve or gain map and the input is ARW | Not an explanation for these five; relevant only for DNG inputs |

### Ruled out for this baseline

Both exports are 8-bit sRGB with embedded sRGB profiles (the ICC byte lengths differ, but both descriptions are sRGB); dimensions match. Lightroom XMP has `Sharpness=0`, `ColorNoiseReduction=0`, `LuminanceSmoothing=0`, `Clarity2012=0`, `Texture=0`, `Dehaze=0`, `GrainAmount=0`, and `PostCropVignetteAmount=0`; output sharpening is not set. Lightroom did not apply distortion or vignetting to these samples, only lateral CA `[3]`. The Sony DCP has no ProfileToneCurve or ProfileGainTableMap, so those DNG stages are not the missing term here.

### Controlled next tests

1. Adopt TCA-only for the neutral compatibility baseline (measured gain already: 1.8204→1.7683 mean; exact 1.697→1.787).
2. Replace Lanczos3 at export with a Lightroom-like adaptive bicubic (interpolate bicubic/bicubic sharper for downsampling), test linear vs gamma-encoded sampling, and rerun all five images; isolate this before refitting colour.
3. Complete Adobe Standard DCP staging: interpolate ForwardMatrix1/2 by the dual-illuminant mix, move LookTable after baseline exposure and before tone, then compare `full` against the compatibility path; ablate each stage.
4. Test a linear ProPhoto/RIMM working-space path in the compatibility shader and re-check hue-bin error (currently strongest at 150–180° and 270–330°).
5. Test highlight recovery separately using synthetic ramps and holdout images before attributing the highlight residual to the profile.
6. Test as-shot neutral/dual-illuminant white balance separately; do not mix it with exposure changes.
7. Only if the residual persists after 1–6, evaluate an alternative demosaic; Adobe's standard demosaic remains undocumented, so pixel-exact parity may require a tolerance-based criterion rather than exact 8-bit equality.

## 30 December — first controlled experiment round

The plan in `experiment-plan.md` was started as single-variable ablations against the fixed clean baseline. Detailed tables, artifacts and gate decisions are in `experiment-results.md`.

- **E2 (TCA-only):** mean MAE 1.8204→1.7683, exact 1.697→1.787%, within-10 96.203→96.416%; all five images improve. Controls (TCA-off repeat, anchor) are pixel-identical. TCA-only passed and is the accepted neutral setting for later rounds.
- **E3 (resampling):** offline same-library bicubic improves on Lanczos by 0.0553 MAE (TCA off) and 0.0486 (TCA on), but direct output differs from offline output by 0.11–0.16 MAE, so only the direct Rust filter hook is authoritative. Direct RapidRAW CatmullRom gives 1.7202 mean MAE, 1.922% exact, 96.455% within-10 vs Lanczos3 1.7683 / 1.787 / 96.416; all five images improve. CatmullRom is a production candidate but is on hold pending edge-spread, border and 16-bit diagnostics.
- **E5 negative control:** `rawHighlightCompression` 0 vs 2.5 is pixel-identical on all five images; the setting is unused on this path and cannot support a recovery claim.
- **E1 (DCP order):** moving the baseline gain before `ProfileLookTable` improves `full` mode from 3.8465 to 3.6189 mean MAE (all five improve; parent replay residual 0.0176–0.0276), confirming LookTable-after-exposure ordering. The `full` path is still far worse than compatibility (3.6189 vs 1.7202) and is not a production candidate.
- **E7 (absolute WB probe):** applying the XMP As Shot Kelvin/tint as RapidRAW absolute `whiteBalance` worsens all five images (mean 1.7683→4.0782). Lightroom's displayed K/tint cannot be copied into RapidRAW's absolute WB model.
- **E4/E5-primary/E6:** not run. E6 remains closed because the demosaic stop gate is not met (CatmullRom edge/flat MAE ≥1.5× on only 1 of 5 images; residual still above 1.0 MAE / 99% within-10).

## Sources

[1] https://download.adobe.com/pub/adobe/dng/DNG_Spec_1_7_1_0.pdf — Digital Negative (DNG) Specification 1.7.1.0
[2] https://www.adobe.com/digitalimag/pdfs/highlight_recovery.pdf — Highlight Recovery in Camera Raw
[3] https://helpx.adobe.com/x-productkb/multi/lens-profile-support.html — Work with lens profiles in Photoshop, Lightroom, and Camera Raw
[4] https://helpx.adobe.com/lightroom-classic/desktop/process-and-develop-photos/enhance-details.html — Improve image quality using Enhance
[5] https://ptgmedia.pearsoncmg.com/imprint_downloads/peachpit/peachpit/lightroom4/pdf_files/LightroomRGB_Space.pdf — The Lightroom RGB space (The Adobe Photoshop Lightroom Book)
[6] https://community.adobe.com/questions-675/which-resampling-algorithm-does-lightroom-964716 — Which resampling algorithm does Lightroom use? (Adobe Community)
