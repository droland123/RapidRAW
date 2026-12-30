# Lightroom–RapidRAW controlled experiment plan

## Executive summary

Measure TCA-only first, export resampling second, and DCP stage ordering third. Keep the current compatibility rendering as the reference arm; do not refit its curves while measuring structural changes. White balance, working primaries and highlight recovery follow, with demosaic behind an explicit residual-error gate. A successful experiment establishes a repeatable, multi-image effect; it does not establish that RapidRAW implements Adobe's proprietary renderer.

This is a source-grounded investigation plan, not a defect review. No rendering, builds, numerical experiments or production edits were performed. Codex drafted it against the sanitized `7ec89301` snapshot; repository citations are relative to the repository root and line ranges refer to that snapshot. Execution will use the local checkout and its provisioned toolchain plus the proof inputs and benchmark programs outside the repository; no external links or home paths are execution prerequisites.

## Evidence and experimental contract

### Reported measurements, not new results

Let **R** mean `docs/lightroom-compatibility/rapidraw_lightroom_compatibility_report.md`.

| Report context | Quoted measurement | Interpretation for this plan |
|---|---|---|
| Active detail-neutral clean references, width 2000, compatibility ON | Mean MAE **1.8204**, exact **1.697%**, within-10 **96.203%**; per-image MAE 03 **1.562**, 10 **1.715**, 15 **2.2743**, 16 **1.428**, 22 **2.1225** | Historical anchor, not a newly reproduced baseline. R:173–182. |
| Active DCP mode retest | `matrix` 7.2804; `full` 3.8465; `acr` 31.7743; `rtm` 6.0739; `rt` 2.3661 mean MAE | Whole-mode comparisons change several mechanisms; they are not single-stage causal estimates. R:184–194. |
| TCA-only, all five | Mean MAE **1.8204 → 1.7683**, exact **1.697 → 1.788%**, within-10 **96.203 → 98.757%**; all five improved | Strongest prior evidence, repeat with explicit lens provenance. R:213–217. |
| Resize study, image 03 only | Direct RR **1.4771**; full-resolution then Lanczos **1.4835**, bilinear **1.319**, bicubic **1.3402**, nearest **2.9531** | Different study baseline from active 03 MAE 1.562. Do not substitute or pool them. R:217. |
| Older, non-current experiments | Equal blur radius 8 reduced mean about 2.482 to 1.80; removing pre-curve clamp later gave identical output; fitted broad corrections failed holdout validation | Motivation for spatial/stage diagnostics, not predicted performance of the current clean set. R:69–81, 122–140. |

The brief separately quotes image 03 full-auto lens correction MAE **18.46**; the report describes full-auto as much worse but does not give that value in its missing-variable table. Label 18.46 as **brief-quoted**, not reproduced or a current TCA-arm result. Lightroom internals, adaptive bicubic and PV15.4 assertions here are hypotheses informed by the supplied report (R:200–226), not independently established external facts.

### Inputs, isolation and fixed conditions

Use image IDs **03, 10, 15, 16, 22**, paired by source identity with the active `lr_neutral/clean` PNGs. The source scan found no ARW or DCP files in the sanitized repository. Required proof inputs and benchmark programs are placeholders, never dependencies on the owner's home or historical scratch directories:

- `/work/inputs/PLACEHOLDER-proof5/raw/{03,10,15,16,22}.ARW`: disposable copies, no inherited edits.
- `/work/inputs/PLACEHOLDER-proof5/lr_neutral/clean/{03,10,15,16,22}.png`: unchanged reference copies.
- `/work/inputs/PLACEHOLDER-Sony-Adobe-Standard.dcp`: same profile for every DCP arm, identity recorded when supplied.
- `/work/inputs/PLACEHOLDER-proof5/lr_full16/`: optional matched full-resolution, 16-bit reference exports. Their absence blocks claims about full-resolution Lightroom accuracy, but not RR-to-RR export isolation.
- `/work/experiments/`: future settings, manifests, input copies, output images and logs. This investigation creates none of them.

Use fixed SDR sRGB, 8-bit PNG, width 2000 as the primary endpoint. Match actual height, orientation, crop and pixel origin exactly; do not register, blur or normalize away an error in the primary score. Full-resolution 16-bit TIFF sRGB is a paired diagnostic, not a substitute for the primary comparison. Scene-linear float taps must be saved before display encoding/clipping; a 16-bit TIFF export is still display-rendered.

Fixed settings: `lightroomCompatibility=true`, `enableBaselineExposure=true`, `baselineExposure=0.7`, `rawHighlightCompression=2.5`, `captureSharpening=0`, `rawPreprocessingColorNr=0`, `removeHotPixels=true`, `useAppleRaw9=false`, `tonemapperOverrideEnabled=false`, `applyPreprocessingToNonRaws=false`. Use explicit neutral adjustments, camera match off, basic tone mapper, identity curves, exposure/temperature/tint zero, no LUT, masks, crop, detail adjustments, grain or output sharpening. Construct complete overrides from the supplied `src/utils/defaultAdjustments.json`, then apply the experiment-specific fields; `neutral_adjustments` uses this same default source (`render/adjustment_utils.rs:199–224`). Compare the resulting baseline to the minimal historical override before adopting it; do not silently change the anchor. Keep both lens distortion and vignetting disabled throughout. Freeze raw-decoder backend and GPU adapter/driver; run a separate backend equivalence control before pooling results. Record whether fast development or an embedded preview was used; neither is acceptable as the full RAW baseline.

These are experimental settings, not application defaults. `AppSettings` uses camelCase serialization (`src-tauri/src/app/settings.rs:662–664`). Defaults include compatibility false, baseline enabled/0.7, compression 2.5, NR 0.5, capture sharpening 100, raw decoding auto and hot-pixel removal true (`settings.rs:597–607,1019–1028,1077–1099`). The neutral benchmark intentionally overrides NR/sharpening. Baseline compensation also consults metadata (`decode/baseline_exposure.rs:38–69`), so log the effective exposure rather than assuming all inputs receive exactly 0.7 EV.

Settings live at Tauri `app_data_dir()/settings.json`, not in the adjustments file (`app/settings.rs:1126–1136`). On an isolated Linux execution, use `XDG_DATA_HOME=/work/experiments/state/data`; with app identifier `io.github.CyberTimon.RapidRAW` (`src-tauri/tauri.conf.json:1–3`), the expected settings file is `/work/experiments/state/data/io.github.CyberTimon.RapidRAW/settings.json`. Confirm the resolved location and loaded values in the execution manifest. Set cache/config/temp locations under `/work` too; never copy or read live user settings. Partial settings load through the default-merging path (`app/settings.rs:1267–1297`); nevertheless dump effective settings to detect ignored fields. Disable update checks in the isolated settings. Do not launch the application until all application/toolchain data paths are contained and offline resources are provisioned.

The per-image override is a **file path** passed to `--adjustments`; it replaces sidecar adjustments through `GlobalOverride` (`export/mod.rs:1150–1169`). App preprocessing settings must not be put there. Exports can write sidecars: use copies under `/work`, never render `/in` originals (`AGENTS.md:32–36`; metadata persistence in `decode/image_loader.rs:207–211`).

### Commands and proposed runner interface

All commands below are **future execution shapes**, not commands run during this planning task. No implementation hooks or benchmark script currently exist just because a name appears here. A disposable runner may eventually be documented at `docs/lightroom-compatibility/experiments/run.py`; execute its supplied copy at `/work/experiments/run.py` and remove temporary harnesses before any production submission. Do not add it to this repository during the planning task.

Only use locally provisioned toolchains, dependencies and application resources. The sanitized planning snapshot omits `Cargo.lock` and redacts one type token; use the local `fork/lr-baseline-parity` checkout, which carries `src-tauri/Cargo.lock`, and build offline with `cargo +1.100 --locked` rather than generating a new dependency resolution. If offline build prerequisites or a runnable provenance-matched binary are absent, record **blocked: execution inputs/toolchain**, do not download or repair the repository. The requested toolchain spelling and confirmed CLI syntax are:

```bash
# Future build shape, only in an authorized disposable execution copy.
# CARGO_HOME/RUSTUP_HOME and build caches must already be provisioned under /work.
cd /work/repo/src-tauri
cargo +1.100 build --offline --locked --bin RapidRAW --target-dir /work/experiments/target

# Future clean baseline, with isolated settings already installed by the runner.
env -u RAPIDRAW_DCP_PATH -u RAPIDRAW_DCP_MODE \
  XDG_DATA_HOME=/work/experiments/state/data \
  XDG_CONFIG_HOME=/work/experiments/state/config \
  XDG_CACHE_HOME=/work/experiments/state/cache \
  TMPDIR=/work/experiments/tmp \
  /work/experiments/target/debug/RapidRAW export \
  /work/inputs/PLACEHOLDER-proof5/raw/03.ARW \
  --output /work/experiments/base/03.png --format png --color-space srgb \
  --resize-width 2000 --adjustments /work/experiments/adjustments/base.json \
  --on-conflict overwrite
```

Repeat for all five in fresh processes with isolated per-arm state. For native-size diagnostics omit `--resize-width` and use `--format tiff --tiff-bit-depth 16 --color-space srgb`. Do not use `--export-original` as a scene-linear stage tap. CLI defaults are JPEG quality 90, no resize, SDR, metadata off (`app/launch_request.rs:85–103`); TIFF defaults to 16-bit (`export/settings.rs:9–15`). Width resize sets `dont_enlarge=true` (`app/launch_request.rs:224–246`). There is no confirmed CLI resize-kernel, DCP-stage, demosaic-algorithm or working-space flag. `--color-space prophoto-rgb` changes output space, not processing primaries (`app/launch_request.rs:148–169`). DCP environment variables are read in `decode/dcp.rs`, not `app/launch_request.rs`.

The proposed runner's subcommands in later sections are a specification to implement, not existing CLI options. Common interface:

```text
run.py preflight --manifest /work/experiments/manifest.json
run.py render --experiment ID --arm ARM --ids 03,10,15,16,22 --width 2000
run.py compare --experiment ID --reference /work/inputs/PLACEHOLDER-proof5/lr_neutral/clean
run.py decide --experiment ID
```

`render` must use argument arrays, fresh processes and explicit environment dictionaries; unset both DCP variables unless the arm requires them. Save source/profile/binary/settings/adjustment identities, command arguments, dimensions, actual backend, GPU texture limit, resolved lens and effective exposure. No network, automatic installs or dependencies on absent historical benchmark scripts. Stage hooks, settings changes and outputs require later execution authorization; this plan itself changes no repository files.

### Metrics and shared promotion gate G

For RGB uint8 arrays of identical dimensions, calculate in signed or float arithmetic:

```text
D = abs(float(RR.rgb) - float(LR.rgb))
MAE_i = mean(D)                       # channel levels on 0..255
exact_i = 100 * mean(max(D,axis=RGB) == 0)
within10_i = 100 * mean(max(D,axis=RGB) <= 10)
aggregate = unweighted arithmetic mean of the five per-image scores
```

Require opaque alpha before ignoring it. Decode pixels rather than comparing PNG file bytes or ICC byte counts. Keep code-value sRGB scoring distinct from linear-light, XYZ/Delta-E, hue-bin and 16-bit scoring. For 16-bit diagnostics report normalized error separately (or explicitly convert to 255-scale); never compare integer scales directly. Compute edge/flat masks and hue/luma bins from the fixed reference, not a treatment that can move pixels between bins. Include whole-frame scores plus fixed central/border ROIs. For hue use circular differences and exclude near-neutral/dark pixels with preregistered thresholds (reference saturation >0.1 and value >0.1); publish counts for sparse bins.

Proposed gate **G**, fixed before new measurements: mean MAE improvement at least **0.03** and above **3×** the largest repeat-control MAE variation; improvement on at least **4/5 images**; no image regresses by more than **0.02 MAE**. Mean within-10 must not fall by >0.10 percentage point, no image by >0.25 point; mean exact must not fall by >0.10 point. Report exact even when unchanged; do not optimize it alone. Repeat A–B–A for all five. Require the effect to survive the relevant stage diagnostic and native-size/precision control, with no unexplained clipping, geometry or neutral-ramp regression. Experiment-specific criteria below add to G. Failure means **do not promote**; a reproducible null or regression can still answer a hypothesis.

Five images are insufficient for broad camera generalization. Any fitted parameter needs leave-one-image-out selection with the held-out image unused, followed by new independently supplied holdouts before product adoption. Use a global parameter set, never per-image optimal settings. Report interaction studies separately from one-variable estimates. Publish a row per image/arm, repeats, deltas, diagnostics and pass/fail reason; leave numerical fields unfilled until measured.

## Confirmed pipeline map

1. `decode_base_image` selects rawler unless Apple RAW is enabled, passes compression/NR/hot-pixel settings to `develop_raw_image` (`decode/image_loader.rs:185–199,219–270`). `develop_raw_image` applies List1 opcodes, linearizes, optionally repairs hot pixels, derives WB/matrices, then chooses binned fast development or full `Mosaic::develop`; the full branch retains headroom 1000 versus fast-path 1 (`decode/raw_processing.rs:53,319–395,414–454`).
2. `Mosaic::develop` attempts GPU then CPU demosaic; the CPU demosaic result still goes through `finish_rgb`, which can itself use GPU (`decode/demosaic.rs:566–598`; `decode/develop.rs:547–569`). Pin `rawDecoding="cpu"` to isolate both decode stages in CPU controls; `on_gpu` returns no GPU path for that setting (`decode/gpu_fallback.rs:67–72,210–225`). This does not imply CPU-only final export rendering.
3. Camera-aware finishing performs highlight reconstruction, matrix conversion, gamut handling and optional NR. CPU `Highlights::developed` calls `rebuild`/`refill` before matrix and gamut operations (`decode/develop/cpu.rs:30–55,280–355`); GPU enables HIGHLIGHTS and COLOR together when a camera is present (`decode/develop.rs:281–292`). DCP profile application follows this finishing on the common CFA path (`decode/raw_processing.rs:437–454`).
4. `CameraToWorking::new`, `apply_dcp` and `apply_profile` determine DCP coordinates (`decode/raw_processing.rs:216–297`). Ordinary/non-RT matrices use gamut compression; RT sets compression to none and converts its ProPhoto result back to WORKING. This is another reason `full` versus `rt` is not a one-variable experiment.
5. `base_look` chooses tonemapper, metadata/settings exposure and compatibility offset (`render/adjustment_utils.rs:299–329`); the compatibility offset is **0.275**, vibrance offset **−0.05** (`render/options.rs:31–32`). Uniforms gate compatibility on raw and no camera match, add exposure/vibrance and encode normal compatibility as 1, ACR-active compatibility as 2 (`render/uniforms.rs:558–574,702–724,806–814`).
6. The main shader applies exposure before `display_transform`; the basic raw transform applies compatibility shoulder start **0.80**, range **0.17**, then `basic_raw_curve`; global curves precede the fitted compatibility function, followed by mask curves (`shaders/shader.wgsl:1742–1773,2195,2285–2315`). Fitted compatibility works through extended sRGB, includes per-channel curves and highlight corrections (`shader.wgsl:1865–1876,1926–1952`). ACR value 2 suppresses this fitted-curve call, but still satisfies the shoulder predicate; do not treat `acr` as simply swapping a tone curve.
7. Output conversion/transfer follows rendering (`shader.wgsl:1958–1963`). The export pipeline then applies export geometry (`export/mod.rs:171–222`). PNG requests EightBit rendering; 16-bit TIFF requests SixteenBit (`export/settings.rs:272–284`), with corresponding RGBA buffers returned before resizing (`render/gpu/output.rs:591–614`). `apply_export_geometry` uses Lanczos3 (`export/geometry.rs:483–500`), with `resize_unclamped` handling float peaks (`geometry.rs:463–480`). Therefore ordinary SDR PNG resize acts on **encoded 8-bit samples**, not scene-linear RAW. Also check `fit_to_gpu`, which can independently downscale oversized inputs before rendering (`render/source.rs:533–552`; `export/mod.rs:82–84`).

## Ranked experiments and dependency decisions

Rank is practical execution priority, balancing evidence confidence, plausible effect and implementation effort. Magnitudes are **predictions**, not additive gains or measured outputs. Cost estimates mean future diagnostic work, not production commitments.

| Rank | Variable / experiment | Confidence in measurable gap | Predicted mean MAE effect | Diagnostic cost |
|---|---|---|---|---|
| 1 | E2 TCA-only | High; five-image report | Reduction about 0.03–0.08 | Low: JSON and provenance logging |
| 2 | E3 export resampling | Medium-high; one-image report | Reduction 0.05–0.20; null possible elsewhere | Low–medium: offline resizer, then narrow hook |
| 3 | E1 DCP staging | High that stages differ; medium-low on match gain | 0–0.30 reduction versus same-DCP parent; regression possible | High: stage separation, exposure ownership, taps |
| 4 | E7 as-shot neutral | Medium-low | 0–0.10 reduction; likely small/null | Low for output adaptation; medium for raw neutral hook |
| 5 | E4 working primaries | Low–medium | 0–0.10 reduction or regression | Medium–high: consistent CPU/GPU matrices and invariants |
| 6 | E5 highlight recovery / process rendering | Medium for localized effect, low for Adobe formula parity | 0.03–0.20 reduction if supported; bypass may worsen | Medium–high: float taps and synthetic clips |
| 7 | E6 standard demosaic | Low for improvement at width 2000 | 0–0.05 reduction or regression | High: algorithm hook, native-size validation |

```text
P0 inputs/settings/repeatability/backend and GPU-size gate
 ├─ E2 TCA: off vs on with distortion/vignette off
 └─ E3 resize: same immutable rendered buffer, one kernel at a time
       └─ freeze measured spatial baseline (also retain original anchor)
           └─ E1 DCP: stage taps → Look/exposure ordering → matrix/HSM sub-ablations
               └─ E7 neutral-only; then DCP mix-only follow-up if needed
                   ├─ E4 working primaries
                   └─ E5 reconstruction/shoulder separated
                       └─ material residual + spatial localization gate → E6
```

E2 and E3 can initially compare independently to the original anchor. Then run a labelled 2×2 confirmation (TCA off/on × chosen resizer), changing only one factor along each paired edge; do not add their improvements arithmetically. Freeze the selected spatial treatment or the original if no treatment passes. DCP structural diagnostics proceed even if DCP candidates remain worse than compatibility, but do not replace the production/reference look with them.

Decision points:

- **Resampler mismatch supported:** an unchanged encoded full-size RR buffer improves against Lightroom only when its resize kernel changes, while upstream taps are identical. Repeat across scale ratios before calling a candidate adaptive.
- **Profile-stage mismatch supported:** broad hue/chroma errors persist at native size/equal blur and react to DCP stage order or matrix-only changes, with WB/exposure and neutral patches controlled. A failed `full` mode alone cannot establish this.
- **Neutral interpretation supported:** neutral-patch chromaticity improves with fixed profile mix and exposure; only then test whether changing mix adds an independent effect.
- **Hardware/export-only:** scene taps agree but final pixels differ across GPU/precision/fit-to-GPU paths, or resizing a common buffer reproduces the difference. Resolve that path before changing raw algorithms. CPU versus GPU decode is a backend control, not an Adobe demosaic comparison.
- **Highlight stage supported:** differences begin at reconstruction or shoulder on synthetic clipped channels while unclipped controls remain stable. A change only in encoded/clipped PNG is insufficient.
- **No curve refitting:** freeze all fitted compatibility coefficients and exposure/vibrance offsets during structural experiments. If a known stage remains wrong or its invariants fail, stop tuning the downstream fit. After structure is resolved, any future refit is a separate, holdout-validated task.

## E1 — Adobe Standard DCP staging

**Hypothesis.** Applying a value-dependent LookTable before exposure changes hue/saturation and highlight value lookup relative to applying it afterward. Matrix normalization/interpolation may contribute separately. Correct stage order should reduce broad chromatic residuals on some images, but compatibility curves may already compensate for them, so improvement over the compatibility anchor is not guaranteed.

**Code path and smallest hooks.** `DcpProfile::load` reads/inverts ForwardMatrix2 into `matrix_input`, parses both matrix sets, sets table/tone flags (`decode/dcp.rs:374–477`). `set_neutral` updates HSM mix even on non-RT modes (`497–507`); `rt_camera_to_prophoto` gates on an `rt` prefix, mixes ColorMatrix/ForwardMatrix and applies white normalization/D65→D50 (`537–596`). Table indexing is `[value][hue][sat]` (`61–93`); `read_table` converts file triples to internal `[sat_scale,val_scale,hue_shift]` (`212–233`); value encoding is read and used (`104–130,236–240`). `apply` calls HSM then Look then optional ACR3, with **no exposure between them** (`621–647`). On CFA inputs, those calls precede shader exposure (`raw_processing.rs:449`; `shader.wgsl:2195`).

Introduce only future diagnostic hooks: separate `apply_hsm` and `apply_look` at the existing implementation, capture camera RGB, XYZ D50/ProPhoto, post-HSM, post-exposure, post-Look and pre-tone float buffers, and pass the effective baseline gain once. Derive that gain from the recorded exposure uniform: `apply_linear_exposure` multiplies by 2 raised to the exposure value (`shaders/shader.wgsl:882–886`), not by a guessed UI slider scale. Do not implement a new profile loader or new UI. Matrix orientation must be tested by neutral/primary mapping, not inferred from a report's prose about ForwardMatrix direction.

**Controlled setup.** All five at 2000px/8-bit sRGB plus native-size 16-bit and float taps. Freeze E2/E3 choice, raw backend, raw WB neutral, DCP identity, HSM mix, matrices, gamut policy, tone/compatibility flags, total exposure and vibrance. Preserve the compatibility-only anchor as a separate reference. A test input going to DCP tables must be linear ProPhoto with D50 white; log and verify that assertion.

**Single-variable ablation.** Primary A/B uses the **same `full` matrix and HSM**. A evaluates `Look(HSM(P))` then exposure later; B evaluates `Look(g × HSM(P))`, removes only that same baseline gain from its later application, and leaves all other shader settings unchanged. To avoid conflating relocation of exposure across other stages, the diagnostic fork should place the exposure slot beside Look in **both** arms: A `g × Look(HSM(P))`, B `Look(g × HSM(P))`. First prove A reproduces the unmodified parent within declared tolerance; if not, keep it as a controlled stage-buffer experiment and do not attribute the full export change solely to Look order. User exposure remains zero, no double gain; verify the no-Look control commutes to within float tolerance.

Then perform separately labelled pairs, not one bundled treatment: fixed ForwardMatrix2 versus interpolated ForwardMatrix1/2 with identical WB/mix/gamut policy; HSM bypass versus HSM enabled; fixed HSM2 versus mixed HSM with the matrix fixed. Reuse existing RT calculations where appropriate but freeze their additional transformations. Do not compare `full` directly with `rt` as a matrix-only ablation. Tone replacement is a subsequent pair, only after ordering is understood; `acr` is a whole-mode diagnostic, not that isolated pair.

**Commands/script shape.** Using the same export flags and isolated state as above:

```bash
env RAPIDRAW_DCP_PATH=/work/inputs/PLACEHOLDER-Sony-Adobe-Standard.dcp \
  RAPIDRAW_DCP_MODE=full \
  /work/experiments/target/debug/RapidRAW export \
  /work/inputs/PLACEHOLDER-proof5/raw/03.ARW \
  --output /work/experiments/E1/full/03.png --format png --color-space srgb \
  --resize-width 2000 --adjustments /work/experiments/adjustments/spatial-fixed.json

# Proposed runner dispatches distinct diagnostic builds/hooks; these are not app flags.
python /work/experiments/run.py render --experiment E1 --arm look-before-exposure --ids 03,10,15,16,22 --width 2000
python /work/experiments/run.py render --experiment E1 --arm look-after-exposure --ids 03,10,15,16,22 --width 2000
```

Run `matrix`, `full`, `rtm`, `rt`, `acr` only as labelled inventory/reference arms in separate processes if useful. Unset both variables for the compatibility anchor: setting a path with an empty mode still loads the matrix (`dcp.rs:376,441–443`); an unknown nonempty mode can enable tables. Record successful profile parsing, never silently accept fallback as a DCP result. `fingerprint` uses mode/path/size/mtime (`480–494`); add hook identity to experimental manifests and isolate caches for changed hooks.

**Metrics.** G's full set; per-image hue-bin circular bias/MAE, especially reference hue 150–180° and 270–330° (report R:233); shadow/midtone/highlight bins, neutral-ramp XYZ chromaticity, energy before/after each stage, negative/out-of-range counts and clipping. Check a table identity case and a synthetic value-dependent table around exposure crossings. Float no-Look A/B max difference target ≤1e-5 normalized units.

**Prediction.** Correct ordering could reduce same-DCP-parent mean MAE by 0–0.30, with a larger effect in saturated bright regions; no guarantee it beats 1.8204. Matrix/mix sub-ablation direction is uncertain. These ranges are planning estimates.

**Pass/fail.** Require stage invariants and G against the same-DCP parent to support that mechanism. Require G again against the frozen compatibility anchor before promoting a replacement. Reject a candidate that improves one hue bin by clipping another, loses neutral consistency or double-applies exposure. If synthetic order changes work but image scores do not, record a null contribution for these samples and retain compatibility; do not refit to rescue it.

## E2 — Automatic lateral chromatic aberration correction

**Hypothesis.** Uncorrected relative red/blue geometry contributes a small, consistent edge residual. TCA-only should improve peripheral chromatic edges without changing green geometry or flat-field brightness. It does not imply that full lens correction matches Lightroom.

**Code path and smallest hook.** `lens_selection` accepts `lensCorrectionMode="auto"`; `resolve` tries Lensfun first, embedded metadata second (`adjustments/lens_correction.rs:799–815,1013–1017`). `lens_profile` returns the selected profile (`1059–1060`); embedded extraction reads List3 opcodes (`decode/raw_processing.rs:643–668`) and `embedded_profile` assembles warp/TCA/gain data (`lens_correction.rs:955–975`). Geometry flags default to true and amounts to 100 when missing (`render/geometry.rs:115–148`). TCA uses separate red/blue sampling around green (`shaders/transform.wgsl:93–98,124–133`). No production change is needed for the first experiment. Add only diagnostic logging of selected lens source/name, coefficients, availability and effective flags if existing logs cannot show them.

**Controlled setup.** All five, DCP unset, original Lanczos3, standard contract settings and resolutions. Use identical auto profile selection in both arms. Explicitly set distortion/vignette false and retain identical `transformScale=100`, crop and orientation. Do not silently label Lensfun correction as Adobe's built-in profile: provenance is a measured control.

**Single-variable ablation.** Both adjustment files contain:

```json
{"baselineExposure":true,"cameraMatch":false,"toneMapper":"basic","exposure":0,"temperature":0,"tint":0,"lensCorrectionMode":"auto","lensDistortionEnabled":false,"lensVignetteEnabled":false,"lensTcaAmount":100,"lensTcaEnabled":false,"transformScale":100}
```

B differs only by `lensTcaEnabled=true`. Validate A against the original no-lens neutral anchor; profile lookup with every correction disabled must not alter pixels. If no nonidentity TCA coefficients resolve, classify the test as unavailable, not as evidence that TCA is irrelevant.

**Commands/script shape.** Clone the common export command for every ID, switching only `--adjustments /work/experiments/adjustments/tca-off.json` to `tca-on.json` and output directory. `run.py render --experiment E2 --arm tca-off` and `--arm tca-on` expand to these commands with both DCP variables unset. Keep resolved profile data fixed across repeats; do not fetch a missing Lensfun database. A later coefficient-source comparison would be a separate experiment.

**Metrics.** G, plus border versus center MAE, radial bins of red-green/blue-green edge displacement, channel-edge overlap, green-plane stability and flat neutral-patch brightness. Compare full frame and a fixed common valid ROI to expose boundary sampling artifacts; do not discard the border in the primary score.

**Prediction.** Mean reduction 0.03–0.08, centered on the reported 0.0521; exact modestly higher, within-10 higher. Changes should concentrate near chromatic edges, not broad midtone colors. Do not promise the report's 2.554-point within-10 gain on a different resolved profile.

**Pass/fail.** G plus all five MAEs improve or are within repeat tolerance of improvement; peripheral chromatic-edge error decreases with no green warp or flat-field gain. Require reproducible selected coefficients. If distortion/brightness changes or source resolution differs, invalidate and repeat. Full-auto correction is excluded from promotion regardless of a favorable local crop.

## E3 — Export resampling

**Hypothesis.** Lanczos3 ringing/sharpness and the sampling domain contribute to the resized-reference residual. A fixed bicubic candidate may improve the five-image match; the supplied report does not define enough parameters to reproduce Adobe's adaptive kernel exactly.

**Code path and smallest hook.** `calculate_resize_target` rounds aspect-derived dimensions (`export/geometry.rs:37–69`); `apply_export_geometry` selects Lanczos3 (`483–500`). PNG uses 8-bit buffers before resize (`export/settings.rs:272–284`; `render/gpu/output.rs:591–614`; `export/mod.rs:221–222`). First use an offline resizer on an immutable full-size rendered PNG, requiring no RAW changes. Later hook only the filter argument in export geometry. Retain target dimensions, pixel-center convention, antialiasing support, edge extension and quantization; replacing a library's filter without fixing those details is not an isolated kernel test.

**Controlled setup.** All five; DCP unset, compatibility/RAW settings fixed. Start with TCA off, then repeat with accepted TCA state. Export full-size PNG and direct width-2000 PNG from identical settings. Primary resampling is encoded sRGB 8-bit; independently repeat from full-size 16-bit TIFF to bound double quantization. Never re-import these rendered files into RapidRAW as if they were RAW. No additional tone mapping or ICC conversion in the offline resizer.

**Single-variable ablation.** A: full-size buffer → Lanczos3. B: the identical buffer → Catmull–Rom bicubic (explicit cubic parameter a=−0.5); same antialiasing/coordinates/boundaries. Add bilinear as a separately labelled control, nearest only as a negative diagnostic. Then, with the winning kernel fixed, perform a separate encoded-domain versus linearized-sRGB sampling pair. Do not change domain and kernel together.

An adaptive candidate is optional after a fixed bicubic result: one globally defined ratio-based mixture of a=−0.5 and a=−0.75 kernels, with normalized weights and support expansion for downsampling. Specify weight function before validation (e.g. w=clamp((scale_reduction−1)/3,0,1), scale_reduction=source_width/target_width). This is an explicit experimental approximation, not Adobe's formula; hold it constant across images. Validate 1×, 2×, 3× and 4× ratios using matching references when supplied. Without multi-ratio references, say only “improves at width 2000.”

**Commands/script shape.** Common CLI for each ID once without resize (full PNG), once with `--resize-width 2000`; repeat TIFF16. Proposed:

```text
run.py resample --input /work/experiments/E3/full8 --kernel lanczos3 --domain encoded-srgb --width 2000 --output /work/experiments/E3/lanczos
run.py resample --input /work/experiments/E3/full8 --kernel cubic-a-minus-0.5 --domain encoded-srgb --width 2000 --output /work/experiments/E3/cubic
```

First calibrate offline Lanczos against RR direct export. If pixel identity fails, report coordinate/precision/library differences and do not present bicubic-minus-direct as purely kernel effect. Prefer the same existing Rust `image` implementation for both kernel arms; `Triangle`/`CatmullRom` availability must be checked in the provisioned dependency before implementing, not assumed from an external Python default. No filter CLI exists in this snapshot.

**Metrics.** G, per-image edge/flat/border MAE, edge overshoot/undershoot and gradient energy, native-to-downsample consistency, direct versus offline Lanczos pixel error, 8-bit versus 16-bit diagnostic delta. If only blur improves MAE, also assess edge spread and aliasing so sharpness loss is visible.

**Prediction.** Five-image mean reduction 0.05–0.20 is plausible; the supplied single-image bicubic gain is 0.1369 relative to its direct baseline, not a five-image estimate. The linear-domain variant may worsen matching even if physically preferable. Expect no change in upstream RAW taps.

**Pass/fail.** G across all five, consistent upstream taps, no new border artifacts, and edge-spread width increase ≤10% on preregistered edges. Native-size no-resize arm must be pixel-identical. A direct/in-memory discrepancy must be explained before promoting the integration. If the effect exists only after 8-bit intermediate quantization, classify it as an export precision interaction, not a RAW improvement.

## E4 — Linear ProPhoto/RIMM working primaries

**Hypothesis.** A change of basis alone should be effectively neutral; gamut compression and channel-dependent nonlinear operations can make Rec.2020 and ProPhoto processing differ. A correctly scoped ProPhoto branch may reduce residual hue error, but it is not enough to change an output ICC tag.

**Code path and smallest hook.** `WORKING=REC2020`; ProPhoto is D50 (`render/color_space.rs:43–79`). `RgbSpace::to` includes white adaptation, and cached working luma/matrices derive from WORKING (`89–139`). `with_shader_prelude` injects matching shader matrices/luma (`538–557`). `CameraToWorking` converts DCP tables into ProPhoto already, even when global WORKING is Rec.2020 (`decode/raw_processing.rs:264–275`). Compatibility curves deliberately operate in extended sRGB (`shader.wgsl:1931–1942`), also described by `AGENTS.md:37`. The display ICC helper uses an sRGB transfer and a hard-coded Rec.2020 description (`color_space.rs:260–265`); it is not proof that RAW buffers are gamma encoded.

Future diagnostic build changes the working-space selector to the existing `PRO_PHOTO_RGB`, regenerating all CPU/GPU derived matrices from that one selector. Keep sRGB-referenced compatibility math, output transform and transfer semantics intact. Ensure cached images/profiles cannot cross builds. If a specific nonlinear operation is later moved to RIMM channels, that requires a separate pair; do not bundle it with changing basis. No production-wide space switch is proposed from this plan.

**Controlled setup.** All five, fixed accepted spatial baseline; either no DCP or one frozen structurally measured DCP arm in both treatments. Pin effective WB, exposure, compression policy, tone, 8-bit sRGB output and native TIFF16/float checkpoints. Start with a synthetic linear-only neutral/primary/ramp fixture to establish invariance. Keep D50↔D65 adaptation explicit and applied exactly once.

**Single-variable ablation.** A full neutral pipeline in Rec.2020 primaries; B the same pipeline in linear ProPhoto primaries. The single factor is processing basis, with all derived transforms updated consistently. First disable nonlinear operations in both diagnostic fixture arms and require XYZ-equivalent output; then enable the identical existing pipeline in both. Do not simultaneously remove gamut compression or change HSM.

**Commands/script shape.** Common CLI, same flags/settings, two explicitly recorded diagnostic binary paths `/work/experiments/bin/rec2020/RapidRAW` and `/work/experiments/bin/rimm/RapidRAW`; built with `cargo +1.100 ... --offline --locked` only after an authorized executable source copy is available. Proposed `run.py render --experiment E4 --arm rec2020` versus `--arm rimm`. `--color-space srgb` remains identical; `--color-space prophoto-rgb` is not this experiment.

**Metrics.** G; fixed hue bins, neutral XYZ chromaticity, out-of-gamut/negative counts at each conversion, float XYZ round-trip error, saturation distribution and clipping. Separate sRGB-referenced operations from those using working-space channels in the result attribution.

**Prediction.** Linear-only control should be null (max normalized XYZ error ≤1e-5). Full pipeline could improve mean by 0–0.10 or regress, especially in saturated cyan/blue/green; compatibility's sRGB reference may make it nearly null.

**Pass/fail.** Require linear-only invariance, G for the full pipeline and improved hue error in at least four images without neutral/clipping regression. A large neutral shift or improvement that disappears after correct adaptation invalidates the implementation. Null means primaries alone do not explain the current residual; do not move curves to different channels to force a gain within this experiment.

## E5 — Highlight recovery and ProcessVersion 15.4 rendering

**Hypothesis.** Camera-channel reconstruction and the later compatibility shoulder may explain different portions of highlight residuals. RapidRAW already uses unclipped-channel information; the open question is whether its reconstruction and rendering match this reference, not whether recovery exists at all. The complete Adobe PV15.4 formulas remain unknown in the supplied evidence (R:207).

**Code path and smallest hooks.** `rawHighlightCompression` is read/passed (`decode/image_loader.rs:193,255–263`) but arrives as unused `_highlight_compression` in `develop_raw_image` (`decode/raw_processing.rs:319–327`). Common CFA recovery is `Highlights::rebuild/refill/developed`, with camera WB/clip estimates (`decode/develop/cpu.rs:120–128,280–355`); GPU finishing enables highlight/color work (`decode/develop.rs:281–292`). The fallback `recover_clipped_pixel` exists on a different branch (`raw_processing.rs:151–198,504–524`); do not assume editing it changes Bayer output. Shoulder and fitted highlight corrections are distinct later stages (`shader.wgsl:1742–1763,1931–1942`).

Future hooks bypass only `rebuild/refill` while retaining neutral removal, matrix, gamut handling, crop and clamp; never set `Finish.camera=None` to turn recovery off, because that also removes color conversion. For GPU use an equivalent bypass or fix CPU decode in both arms. Add unclipped camera/after-recovery/pre-shoulder/pre-quantization taps. Separate shoulder-range diagnostic from recovery bypass.

**Controlled setup.** All five, spatial/profile/WB/working-space choices frozen; native float/16-bit and 2000px 8-bit outputs. Synthetic camera-linear ramps include neutral and saturated gradients from 0 through 4× nominal white, known untruncated ground truth, then exactly one, two or all three channels clipped at known sensor limits. Include spatial gradients/patch boundaries large enough for neighborhood reconstruction, plus entirely unclipped controls. Inject at the correct camera input boundary so a synthetic TIFF does not accidentally bypass RAW processing.

**Single-variable ablation.** First negative control: compression setting 2.5 versus 0 only, prediction no pixel effect in this rawler path. Primary recovery pair: A existing recovery, B bypass reconstruction only. This identifies contribution; B is not presumed better. Then a separate shoulder-only pair: A range 0.17, B range 0.20 with start 0.80 fixed, all recovery/curves unchanged. If a new recovery candidate is justified by synthetic results, compare it against current recovery as another isolated pair, not together with a shoulder or profile change. No search over coefficients on the five test images.

**Commands/script shape.** `run.py render --experiment E5 --arm compression-2.5` / `compression-0` writes separate isolated settings JSONs. Proposed `run.py synthetic --experiment E5 --arm recovery-current` / `recovery-bypass` uses diagnostic taps; then common CLI exports with corresponding diagnostic binaries. `--adjustments` retains zero highlights/whites sliders. No CLI recovery flag is claimed.

**Metrics.** G; fixed Lightroom luma bands 192–224 and 240–255, per-channel bias/clipping fraction, known synthetic clipped-channel reconstruction error, hue continuity, ramp monotonicity and derivative near the shoulder, unclipped-channel stability. Report all-channel-clipped cases separately because their original chroma is not identifiable. Score unclipped versus partially clipped regions independently.

**Prediction.** Compression-setting pair should be exactly null; a non-null result requires tracing another active path before interpretation. Recovery bypass is likely to worsen partially clipped-channel accuracy. A justified later candidate could reduce mean by 0.03–0.20, concentrated in bright saturated regions, but increasing shoulder range alone may increase clipping and worsen matching.

**Pass/fail.** Negative control passes only with identical pixels/stage values. To promote a highlight treatment, require G plus ≥10% lower error on preregistered partially clipped synthetic cases, no more than 1e-5 normalized change to unaffected synthetic channels, monotonic neutral ramps and no increased clipping discrepancy versus LR. A treatment improving image 22 while worsening several others fails. A bypass regression establishes that existing recovery helps; it does not establish Adobe parity or justify a rewrite.

## E6 — Standard demosaic (gated, last)

**Hypothesis.** After structural and export effects are bounded, remaining localized color aliasing and edge errors may depend on demosaic. The expected width-2000 gain is small; native-size differences may be much larger. Adobe's optional Raw Details must not be substituted for its unknown standard demosaic (R:208–219).

**Code path and smallest hook.** `Mosaic::develop` dispatches GPU/CPU (`decode/demosaic.rs:566–598`). CPU Bayer stages include `Tile::rcd_vh`, `rcd_green`, horizontal/vertical debias and red/blue reconstruction (`decode/demosaic/cpu.rs:44–60,221–318`); X-Trans selects `MARKESTEIJN` (`62–82,821–825`). Fast mode bins mosaics and changes clamp/NR (`decode/raw_processing.rs:364–368,397–426`), so fast versus full is not a demosaic-only test. Add a temporary CPU demosaic dispatch at `Mosaic::demosaic` returning the same camera RGB representation/crop; retain identical finishing and metadata. Do not modify production GPU code for an initial causal probe.

**Controlled setup.** Only after the stop gate below. All five Bayer sources at native resolution and 2000px, neutral detail settings and all accepted upstream/downstream factors frozen. Same black/white levels, CFA phase, hot-pixel treatment, camera-WB application, padding, active crop, orientation, highlight reconstruction, matrix/profile and resizer. CPU decode in both arms; final export GPU fixed. X-Trans is out of scope for these Sony proofs.

**Single-variable ablation.** A existing full-resolution CPU RCD path; B full-resolution bilinear CFA interpolation as a transparent diagnostic alternative, preserving observed samples and using the same reflected CFA-aware boundary convention. This is an intentionally simple sensitivity control, not a claim of Adobe's algorithm. If available later, an independently supplied alternative can replace B in a preregistered subsequent pair; no external library download or undocumented algorithm dependency now. Never compare CPU RCD to GPU another algorithm, since backend would be a second factor.

**Commands/script shape.** Proposed `run.py render --experiment E6 --arm rcd-cpu` versus `bilinear-cpu`; runner uses settings `rawDecoding="cpu"`, fresh binaries/hook IDs, common PNG and native TIFF16 invocations. Synthetic test scene → mosaicing with exact CFA phase → A/B → common finishing is a separate fixture path. `cargo +1.100` offline build shape applies to both; no `--demosaic` flag exists in the examined parser.

**Metrics.** G; native-resolution and 2000px edge MAE, color zipper/false-color energy, edge spread, flat-region means, fixed border strips, synthetic reconstruction error and measured time/memory. Record error after equal low-pass filtering as a secondary localization diagnostic, never replace the unblurred primary metric.

**Prediction.** Bilinear may worsen rather than improve; any better alternative is estimated at 0–0.05 mean MAE reduction at width 2000. A visible native-size sensitivity with null downsampled effect means this variable does not materially explain the active benchmark.

**Pass/fail.** G plus ≥10% reduction in fixed native edge/chroma error, no ≥10% loss of edge sharpness, unchanged flat-field color within 1e-5 normalized and no new CFA-border artifacts. CPU/GPU equivalence of any eventual implementation is a later integration requirement. Do not promote a smoothing algorithm solely because it lowers MAE.

**Stop condition before demosaic.** Do not implement or recommend changing demosaic until E2, E3 and E1 have measured, valid results (including nulls), E7/E4/E5 have been measured or explicitly shown inapplicable, and no failed stage invariant remains. Define material residual prospectively as mean MAE >**1.0** or mean within-10 <**99%**, plus edge-region MAE at least **1.5×** flat-region MAE on at least three images. These are investigation thresholds, not claimed industry tolerances. If residual is below threshold, mainly broad color/tone, or required references/hooks are missing, stop demosaic work and report the current tolerance/uncertainty. Do not use its complexity to postpone unresolved profile/export decisions.

## E7 — As-shot white balance and dual-illuminant neutral

**Hypothesis.** Raw neutral interpretation or its use in selecting profile illuminant mix could create coherent hue bias. Lightroom's displayed As Shot 3250 K/+4 is not automatically identical to RapidRAW's temperature/tint convention. WB adaptation and DCP matrix/table interpolation must be varied independently.

**Code path and smallest hook.** `camera_neutral` takes inverse metadata WB coefficients; `as_shot_color` already blends raw-profile A/D65 color matrices when available (`decode/raw_processing.rs:778–798`). `WhiteBalance::from_dual_illuminant_camera_neutral` iterates inverse-temperature weights (`decode/white_balance.rs:173–200`); `camera_to_working` uses Bradford neutral adaptation (`234–249`). Thus “dual blending only in rt” is too broad: **DCP ForwardMatrix interpolation** is RT-specific, but metadata WB blending and non-RT DCP HSM blending exist (`decode/dcp.rs:497–518,537–596`; `raw_processing.rs:224–234`). Absolute `whiteBalance` object and relative `temperature`/`tint` controls are distinct (`white_balance.rs:263–271,146–155`).

Initial diagnostic logging needs raw WB coefficients, derived neutral, metadata matrix identity, estimated xy/temperature/tint and DCP mix. A narrow raw-neutral override hook, if needed, must preserve exposure normalization and freeze the profile mix; setting a display adjustment alone does not change the decoder's DCP neutral. Reuse existing conversions; no new Kelvin-to-RGB approximation.

**Controlled setup.** All five, spatial and DCP structure fixed, effective exposure constant, no tone fitting. Use per-image XMP only when supplied and verify the brief's 3250/+4 applies to each; do not assume one value for all scenes. Primary 2000px sRGB8 and native TIFF16/float; preregister actual neutral patches independent of treatment outputs. If no genuine neutral reference is available, synthetic neutral tests plus image deltas can show sensitivity, but cannot prove a new WB is correct.

**Single-variable ablation.** First output-adaptation probe A: as-shot, relative temperature/tint zero. B: absolute `"whiteBalance":{"temperature":3250,"tint":4}` with relative values still zero and decoder/profile mix unchanged, only for images whose supplied XMP has those values. This is explicitly a numerical-convention sensitivity probe. Primary causal neutral pair then uses A metadata neutral versus B a separately justified candidate camera neutral, holding matrix/HSM mix and luminance normalization fixed. A later pair changes only illuminant mix with neutral held fixed to test DCP selection. Do not put 3250 in relative `temperature`, and do not change exposure to hide a neutral shift.

**Commands/script shape.** Common export calls switch only `/work/experiments/adjustments/wb-as-shot.json` versus `wb-absolute-probe.json`. Proposed `run.py render --experiment E7 --arm neutral-metadata` / `neutral-candidate-fixed-mix` controls the future raw-neutral hook. Record actual settings/profile mix per arm. Keep `RAPIDRAW_DCP_PATH` and mode identical or both unset; `rt` versus `full` is not a WB-only pair.

**Metrics.** G; neutral-patch xy or u′v′ error, per-channel ratios before HSM, gray-ramp luminance, per-image hue bias and DCP mix/temperature changes. Check ratio changes separately from overall gain; expose normalization as measured data. Use synthetic known neutrals at illuminant endpoints and intermediate inverse temperatures, without fitting to the five outputs.

**Prediction.** A genuine neutral mismatch might yield 0–0.10 mean MAE reduction; direct transfer of UI Kelvin/tint may regress. Expect a consistent chromatic direction on neutral patches, not only a one-image exposure gain. Raw dual-illuminant handling already existing makes a null plausible.

**Pass/fail.** G plus lower neutral chromaticity error on all available neutral patches, synthetic neutral consistency ≤1e-5 normalized after adaptation, and mean neutral luminance change ≤0.5%. Failure of the numerical 3250/+4 probe does not disprove the neutral hypothesis. No promotion from per-image fitted WB or a changed profile mix hidden inside the neutral treatment.

## Risks, bounds and execution discipline

- The report contains historical stage descriptions and multiple baselines. This plan uses current source for implementation and labels historical measurements; it does not treat them as new outputs. In particular, retain the current recovery and non-RT HSM blending facts, and do not claim a raw compression slider disables recovery.
- PNG exact matches can rise because of clipping or quantization. Display-rendered TIFF16 reduces quantization but cannot recover pre-display lost headroom. Require float taps, clipping counts and fixed region metrics for structural conclusions. RGB/RGBA and ICC length differences are not by themselves evidence of mismatched processing (R:168,226).
- Shader backend, texture limit, automatic decoder fallback and caching can impersonate an algorithm change. Save backend/size evidence and A–B–A repeats. Abort an arm using an embedded preview, different crop, texture-limit downscale or failed DCP load; do not score it as the intended treatment.
- `AGENTS.md:9–18` requires small, focused changes, no new dependencies/tests, removal of temporary harnesses, and protection of existing edits. A lower MAE does not authorize a global WORKING switch, default demosaic change, persistent experiment toggles, broad refactor or changed sidecar behavior. Diagnostic hooks remain disposable; an eventual production proposal must separately address existing edits. No code, harness, settings or formatter output is written into this snapshot.
- Headless before/after CLI comparisons and copied photos follow `AGENTS.md:36`. Future production work should run its applicable formatting/lint/build checks; this planning task does not run tools that rewrite repository files or fetch dependencies. Source redactions and absent images/toolchain resources are execution blockers, not permission to leave containment.
- Use only supplied `/in` data and `/work` copies, with all outputs/state under `/work`. No host paths, other jobs, service discovery or network access. The report's historical home-directory scripts and vendor binaries are not execution prerequisites. Missing inputs are reported as missing. Unknown Adobe behavior stays unknown.
- Do not publish a performance claim without measured timings (`AGENTS.md:18`). Proposed cost/magnitude estimates above are planning judgments. Final results must list nulls, rejected arms, holdout limits and interaction effects, not just the winning mean.

## Executable first-three-experiments checklist

The checklist is a future execution recipe. Stop at missing prerequisites; do not silently replace fixtures, fetch dependencies or repair sanitized code. The only artifact produced in this planning task is this plan.

1. **Prepare and repeat the anchor, then execute E2 TCA.**
   - [ ] Supply the five source copies and clean reference PNGs at the placeholder paths under `/work`; record identities, dimensions, XMP and neutral-detail settings in `/work/experiments/manifest.json`. Supply a contained offline runnable build/toolchain with provenance; otherwise record the blocked prerequisite and stop.
   - [ ] Implement/provide the temporary runner specified above outside the repository. Set its XDG/cache/temp/toolchain state under `/work`, turn off updates and confirm app settings resolve to the planned path. Pin backend and reject fast/embedded-preview/texture-limit fallback. Do not overwrite `$HOME` or use live user configuration.
   - [ ] Create the fixed app settings and TCA-off/on JSONs under `/work/experiments`; verify their diff contains only `lensTcaEnabled`. Render original neutral anchor twice, reconcile any difference from the report without fitting. Record effective exposure, tone mapper and lens selection.
   - [ ] Run `python /work/experiments/run.py render --experiment E2 --arm tca-off --ids 03,10,15,16,22 --width 2000`, then `tca-on`, then repeat `tca-off`. Run corresponding native TIFF16 diagnostics.
   - [ ] Run `python /work/experiments/run.py compare --experiment E2 --reference /work/inputs/PLACEHOLDER-proof5/lr_neutral/clean` and `python /work/experiments/run.py decide --experiment E2`. Save all five MAEs, mean MAE, exact, within-10 and edge/provenance diagnostics. Freeze TCA only if its gate passes.
2. **Execute E3 on unchanged full-resolution rendered buffers.**
   - [ ] Export each original baseline once as native PNG and once with `--resize-width 2000`; also export native TIFF16 using `--tiff-bit-depth 16`. Use the exact CLI shape above and record no-resize dimensions.
   - [ ] Provide/calibrate the offline resizer against direct Lanczos before interpretation. Run the two `run.py resample` commands specified in E3 on identical full-size buffers, changing only kernel. Score all five; run domain and adaptive candidates only as separately registered follow-ups.
   - [ ] Check G, border/ringing/edge-spread criteria and no-resize identity. Repeat accepted TCA × kernel pairs as a labelled interaction check. Freeze a spatial baseline and preserve the original anchor outputs even if neither treatment passes.
3. **Execute E1 LookTable/exposure ordering before other DCP changes.**
   - [ ] Supply the profile under `/work`, record tag/table/matrix/encoding identity, and reproduce the unmodified `full` reference using `RAPIDRAW_DCP_PATH` and `RAPIDRAW_DCP_MODE=full`; keep the no-DCP compatibility anchor. Stop if the profile fails to load or diagnostic build cannot run offline.
   - [ ] In a later authorized disposable implementation, separate HSM/Look calls, add float taps and explicit exposure ownership. Validate table identity/indexing, D50/ProPhoto coordinates and the no-Look commutation control. Require the before-order arm to reproduce its parent; otherwise limit conclusions to the isolated stage replay.
   - [ ] Run `python /work/experiments/run.py render --experiment E1 --arm look-before-exposure --ids 03,10,15,16,22 --width 2000`, then `look-after-exposure`, then the first arm again. Freeze matrices/mix/WB/curves and all spatial settings. Run native TIFF16 plus stage diagnostics.
   - [ ] Run E1 `compare` and `decide`; record mechanistic pass/fail separately from eligibility to beat the compatibility anchor. Only then start matrix/HSM one-variable pairs. Do not refit compatibility curves or start demosaic while this decision remains unresolved.
