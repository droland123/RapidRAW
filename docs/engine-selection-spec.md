# Pre-edit engine selection and subjective review — full specification

Date: 2026-12-31
Status: working specification; review UI live as a local pilot. Engine changes below are specified for implementation, not all implemented yet.

## 1. Goal

Replace Lightroom parity as the target for RapidRAW's pre-edit pipeline with a measured, explainable engine-selection system:

- Use a single best engine where one engine is consistently best.
- Use per-photo or per-setting selection only where evidence shows that one engine does not dominate.
- Keep the Lightroom compatibility layer as an optional rendering path, not the optimization target.
- Require the owner to validate comparative outputs subjectively before an engine or setting becomes a default.

The matching model answers: given the camera, sensor/CFA type and capture settings, which pre-edit engines should process this photo?

## 2. Current pipeline and findings

Current order in the raw path (`src-tauri/src/decode/raw_processing.rs`, `develop.rs`, `demosaic.rs`):

1. Decode raw data with rawler (`get_decoder`, `decoder.raw_image`). Optional Apple RAW 9 path (`use_apple_raw9`); embedded preview fallback on failure.
2. Apply DNG opcode list 1; linearize samples.
3. Repair hot pixels (`remove_hot_pixels`).
4. Read orientation; neutralize multi-exposure WB; compute camera-to-working profile (`CameraToWorking`) and CFA balance.
5. Demosaic and finish: Bayer uses the custom RCD-style GPU/CPU path; X-Trans uses the custom Markesteijn-style path (`demosaic.rs`). `develop::finish` handles the linear finish and raw-domain denoise. `capture_sharpening` is a settings-driven raw-stage pass.
6. Apply the input colour profile/DCP (`CameraToWorking::apply_profile`).
7. Downstream edit/render stages: white balance, lens correction, tone mapping, adjustments, export resize.

The pilot used five Sony A7 III images (`03`, `10`, `15`, `16`, `22`), all ISO 1600. Findings:

- Hot-pixel removal on/off was pixel-identical on all five.
- Raw colour NR (`rawPreprocessingColorNr`) has a knee at 0.25: mean chroma noise 6.07 -> 1.66, mean chroma detail 4.36 -> 2.46; 0.25 -> 1.0 gains almost no noise but loses more colour detail. Proposed default: 0.25 instead of 0.5.
- DCP mode `rt` beat the other modes on all five against the neutral reference; `cameraMatch` true was worse on all five.
- Basic tone mapping beat AgX on all five against the neutral reference.
- TCA on improved all five. Full auto lens correction was worse.
- Capture sharpening has no single optimal amount: at 100 vs 0, detail gain was 1.9–6.9% while flat-region noise rose 2.0–12.8%, and the tradeoff differed by image. Per-photo/adaptive selection is indicated.
- Demosaic and highlight recovery currently have one implementation each, so no comparative conclusion is possible yet.
- `rawHighlightCompression` had no effect on the raw path (`_highlight_compression` is unused in `develop_raw_image`); it must be wired or removed as a setting.
- Export resize: CatmullRom improved all five versus Lanczos3 in the earlier test; promotion is still on hold.
- All conclusions are one-camera, one-ISO pilot evidence. They do not establish behaviour for A7CR, X-T5, R5, Z8, iPhone 17 Pro or GR III.

## 3. Engine architecture changes

### 3.1 Engine interfaces

Add a small engine registry and per-stage interfaces in `src-tauri/src/decode/` instead of branching inside `develop_raw_image`:

```rust
pub struct EngineId(pub &'static str);

pub struct EngineCapabilities {
    pub cfa: CfaSupport,          // Bayer, X-Trans, monochrome, unsupported
    pub domain: EngineDomain,     // mosaic, linear_rgb, working_rgb, display
    pub backend: EngineBackend,   // gpu_shader, cpu, external
    pub quality: DemosaicQuality, // quality, fast, preview
}

pub trait DemosaicEngine: Send + Sync {
    fn id(&self) -> EngineId;
    fn capabilities(&self) -> EngineCapabilities;
    fn render(&self, input: &MosaicInput, ctx: &RenderContext) -> Result<Rgb32FImage>;
}
```

Use the same pattern only for stages with genuine alternatives: highlight recovery, raw-domain NR, input colour profile, lens correction, base tone mapping and capture sharpening. Demosaic gets its own typed interface because its input is a CFA mosaic. Do not wrap fixed math (linearization, black/white scaling, WB gain arithmetic, orientation, crop) in engine interfaces.

Registry rules:

- Stable string ids, e.g. `rapidraw.rcd`, `rapidraw.markesteijn`, `rawler.ppg`, `rawler.ahd`, `rawler.vng`, `rawler.rcd`, `rawler.bilinear`, `rawler.xtrans.markesteijn`, `rawler.xtrans.vng`.
- An engine declares CFA and quality support; selection must fail closed to the known-good default if support is missing.
- GPU and CPU implementations of the same algorithm share one engine id; backend is an execution detail, recorded in provenance.
- Engine id and backend are part of render/cache keys. Cached renders or thumbnails must not be reused across engine ids.
- Fast/preview paths remain allowed to force bilinear/superpixel; quality paths must honour the selected engine.

### 3.2 Demosaic engine changes

Current engine remains the baseline: custom RCD-style for Bayer and custom Markesteijn-style for X-Trans.

Add adapters for the rawler engines already vendored in the project:

- Bayer: RCD, PPG, AHD, VNG, bilinear.
- X-Trans: Markesteijn, VNG.

Then evaluate librtprocess candidates only if rawler does not produce a winner:

- AMaZE, DCB, LMMSE, IGV, VNG4, AHD, HPHD, RCD, Markesteijn, X-Trans fast.

Licence check: RapidRAW is AGPL-3.0; rawler is LGPL-2.1 and already used; librtprocess is GPL-3 (compatible with the app licence) but is a C/C++ dependency, which conflicts with the project's cross-platform guidance. Therefore: prototype librtprocess in the evaluation harness only; do not wire it into the shipping app unless (a) it wins a preregistered metric, (b) the licence is reviewed, and (c) the C/C++ build cost is accepted.

Engine qualification rule: an engine is retained only if it is best or tied-best on at least one preregistered metric in at least one camera/sensor/setting stratum versus the current baseline. Drop every engine that does not meet this rule.

### 3.3 Highlight recovery

Expose the current recovery path behind a stable engine id; remove the unused `rawHighlightCompression` path or implement it as the parameter of a real recovery engine. Evaluate on synthetic clipped ramps and real clipped scenes. Candidate engines must be named only after implementation; do not promise engine names before they exist.

### 3.4 Raw-domain noise reduction

Keep `develop::enhance` as the current colour-NR implementation. Add a parameterised policy with a default candidate of 0.25. If multiple engines are later added, qualify them with the same rule. Selection may depend on ISO/noise/texture; do not use image identity.

### 3.5 Input colour / DCP / camera match

Keep the DCP modes (`matrix`, `full`, `rtm`, `rt`, `acr`). The pilot candidate default is `rt`; `cameraMatch` defaults off. Add a camera-profile registry keyed by camera model and lens/illuminant data. Never use Lightroom's displayed Kelvin/tint as an absolute RapidRAW white balance value; that was tested and failed (mean MAE 1.7683 -> 4.0782).

### 3.6 Lens correction

Selection is per camera + lens profile, not per photo: TCA candidate on; distortion and vignette only when a matching profile exists; full-auto mode not a default. Keep a manual override.

### 3.7 Base tone mapping

Candidate default: basic raw curve. AgX remains available but is not selected per photo; the pilot showed basic better on all five against the neutral reference.

### 3.8 Capture sharpening

Add an adaptive policy with inputs: measured noise in flat regions, edge/texture density, ISO, camera/sensor. The output is a capture-sharpening amount in the existing range. Keep a fixed override. The current 100 default is a candidate only; 150 clamps to the same output as 100.

### 3.9 Export resize

Keep this outside the pre-edit engine selector. CatmullRom is a candidate for a single global default after the pending promotion checks; no per-photo selection.

## 4. Selection model

### 4.1 Inputs

Primary keys, captured from metadata and validated:

- Camera model (make/model string; normalized).
- Sensor/CFA type (Bayer pattern, X-Trans, monochrome, linear/ProRAW, unknown).
- Lens identity and lens profile availability.
- ISO sensitivity.
- Shutter speed and aperture (as capture settings, not scene light).
- Exposure compensation and baseline exposure.
- Estimated scene light: normalized scene luminance × shutter × aperture × sensor area; record the estimate and its inputs. ISO is gain/noise metadata, not a substitute for light captured.
- Day/night class and optional user scene labels.

Derived features (computed once, recorded with the render):

- Noise estimate from flat/shadow patches.
- Edge/texture density and high-frequency energy.
- Clipped-highlight fraction and deepest clipping channel.
- Moiré-risk score (periodic high-frequency energy).
- Chroma noise estimate.

### 4.2 Policy shape

```json
{
  "version": 1,
  "decoder": {"default": "rawler"},
  "demosaic": {
    "bayer_default": "rapidraw.rcd",
    "xtrans_default": "rapidraw.markesteijn",
    "by_camera": {},
    "rules": []
  },
  "highlight_recovery": {"default": "rapidraw.current"},
  "raw_color_nr": {"default": 0.25, "rules": []},
  "input_color": {"default": "rt", "camera_match": false},
  "lens": {"tca": "on", "distortion_vignette": "profile_only"},
  "base_tone": {"default": "basic"},
  "capture_sharpening": {"default": "adaptive", "amount_override": null}
}
```

Rule precedence: explicit user override > camera/CFA/ISO/conditions rule > camera/CFA default > global default. Rules must be deterministic, explainable and logged. No rule may key on filename, path, image hash or a memorized per-photo decision. Unknown cameras/sensors fall back to the baseline and report which fields were missing.

## 5. Subjective review web app

Location: `/Users/amymaloney/rapidraw-review/`
Server: `server.py`, Python standard library only, bound to port 8788.
Data: `manifest.json`, `images/`, `data/review.json`.

Features already implemented for this pilot:

- Pairwise review of A/B image pairs with candidate labels hidden until a vote is saved.
- Blind pairs for raw colour NR, capture sharpening, DCP mode, base tone mapping, TCA and camera match.
- Gallery view showing every available candidate per image with metrics and full-resolution modal preview.
- Decisions tab: per-stage approval of a candidate, or adaptive/per-photo policy where allowed; notes and clear/update actions.
- Immediate save to `data/review.json`; `/api/export` downloads the decision JSON.
- Pending studies for demosaic and highlight recovery are visible rather than silently omitted.
- Method tab links to this spec and the stage report; coverage list marks fixed/single/pending stages.

API:

- `GET /api/manifest` — study/candidate/comparison manifest.
- `GET /api/state` — votes and approvals.
- `POST /api/vote` — `{comparison_id, choice: a|b|tie|neither, comment}`.
- `POST /api/approval` — `{study_id, selection, notes}`; `selection: pending` clears.
- `GET /api/export` — downloadable `rapidraw-review-decisions.json`.
- Static routes for `/static/*`, `/images/*`, `/SPEC.md`, `/REPORT.md`.

State schema:

```json
{
  "version": 1,
  "votes": {
    "raw_nr|0_vs_0.25|03": {"choice": "a", "a": "0", "b": "0.25", "comment": "", "updated_at": "..."}
  },
  "approvals": {
    "raw_nr": {"selection": "0.25", "notes": "", "approved_at": "..."}
  },
  "updated_at": "..."
}
```

Access: the server is local-network only (Studio LAN/Tailscale); no public internet exposure. It must not be exposed through a tunnel or reverse proxy. The review images are copies; no originals or catalogs are modified.

Promotion rule: an engine or setting is not made a RapidRAW default until the owner has approved it on this page (pairwise votes and/or Decisions approval), or explicitly approves a documented single-option default. Machine approval is not a substitute for the owner's approval.

## 6. Evaluation harness and metrics

Preregister metrics before running comparisons:

- Detail/resolution: MTF50/acutance, high-frequency texture retention.
- Artifacts: false colour/zipper, edge overshoot/ringing, moiré energy.
- Noise: luminance and chroma noise in flat/shadow patches.
- Colour: CIEDE2000 fidelity where a ground-truth or neutral chart exists; otherwise report colour drift without claiming truth.
- Highlight quality: clipping area, transition smoothness, reconstructed-detail plausibility.
- Speed: operational constraint only unless the owner explicitly makes it a qualification metric.

Test data:

- Synthetic ground-truth mosaics for absolute metric calibration.
- Real RAW samples from the camera panel: Sony A7CR, Fujifilm X-T5, Canon R5, Nikon Z8, iPhone 17 Pro (true Bayer RAW DNG; ProRAW is pre-demosaiced and only a separate comparator) and Ricoh GR III.
- Stratify by camera/CFA, ISO/noise, shutter/aperture, estimated light and day/night.

Harness requirements:

- One variable changed per run; fixed anchor; repeat control; record engine id, settings, input metadata and output checksum.
- Export 16-bit TIFF/PNG where measurement matters; never judge quality from lossy JPEG or resized-down previews.
- Preserve synthetic and real outputs under versioned run directories; never overwrite the previous accepted anchor.
- Compare engine candidates within the same stage and same input; do not compare outputs from different tone curves as if they were an engine effect.
- Qualification gate: preregistered metric winner/tie in at least one stratum; no engine survives on anecdotes.

## 7. Implementation plan

Phase 0 — now: review webpage and this spec; freeze the five-image pilot evidence. Owner reviews and approves current candidate defaults.

Phase 1 — engine registry and provenance: add stable ids, capabilities, cache-key participation and manifest output. Keep current behaviour as defaults; prove byte-identical output when selection resolves to baseline.

Phase 2 — demosaic harness: expose rawler engines for Bayer and X-Trans; run synthetic ground truth plus real samples; owner reviews outputs and approves/skips each engine by metric and eye.

Phase 3 — highlight recovery and raw NR: wire the recovery stage, remove or implement the inactive setting, add synthetic clipped-ramp tests.

Phase 4 — adaptive capture sharpening and selection rules: implement noise/texture/ISO features and rules; validate across cameras and ISO strata.

Phase 5 — colour/DCP and lens profiles: camera-profile registry, `rt` candidate default, TCA on, full-auto off; multi-camera validation.

Phase 6 — UI and release: expose engine selection in settings in the existing style; i18n keys in every locale; document settings; keep Lightroom compatibility label exactly "Lightroom compatibility layer"; bump cache tags where outputs change.

## 8. Acceptance criteria

- Every selected engine has a stable id, declared CFA/domain support, provenance log entry and cache invalidation path.
- Baseline selection produces byte-identical output to the current accepted build.
- No default changes without owner review approval recorded in `data/review.json` and a linked spec/result entry.
- Demosaic and highlight candidates are evaluated only where an engine actually exists; pending is an acceptable explicit state.
- Selection works for unknown cameras by deterministic fallback and reports missing metadata.
- Review page works on desktop and phone-sized viewport; votes and approvals survive reload; export reproduces state.
- Licences are recorded for every engine; no C/C++ dependency enters the shipping app without an explicit decision.

## 9. Default change table

| Stage | Current default | Candidate | Evidence | Status |
| --- | --- | --- | --- | --- |
| Decoder | rawler | rawler | single path; no comparison | unchanged |
| Demosaic (Bayer) | RapidRAW custom RCD-style | rawler engines, then librtprocess if needed | none yet | pending harness |
| Demosaic (X-Trans) | RapidRAW custom Markesteijn-style | rawler Markesteijn/VNG, librtprocess | none yet | pending harness |
| Highlight recovery | current path | candidates TBD after wiring | `rawHighlightCompression` was a no-op | pending hook |
| Raw colour NR | `rawPreprocessingColorNr` 0.5 | 0.25 | knee on five images; chroma noise 6.07->1.66 | owner review required |
| Input colour / DCP | compatibility / existing mode | `rt` | best raw-stage mode on five images (2.3661 vs 3.8465 full) | owner review required |
| Camera match | off | off | on was worse on all five | review confirms off |
| Lens correction | depends on profile | TCA on; distortion/vignette profile-only | TCA improved all five; full auto worsened | owner review required |
| Base tone mapping | AgX for raw | basic | basic better on all five vs the neutral reference | owner review required |
| Capture sharpening | fixed 100 | adaptive policy | detail +1.9–6.9% vs flat noise +2.0–12.8% at 100 | owner review required |
| Export resize | Lanczos3 | CatmullRom | 1.7683 -> 1.7202 mean on five; all improve | promotion on hold |
| Review approval | none | `data/review.json` | pairwise votes + decisions | live pilot |

## 10. File-level change map

New or extended files for the engine work:

- `src-tauri/src/decode/engine.rs` (new): `EngineId`, capabilities, registry, policy resolution and provenance types.
- `src-tauri/src/decode/demosaic.rs` and `src-tauri/src/decode/demosaic/`: register the current Bayer and X-Trans engines; add adapters for rawler engines. Keep GPU and CPU implementations behind the same id.
- `src-tauri/src/decode/raw_processing.rs`: resolve the policy from settings/metadata; select engines; carry provenance; remove the unused `_highlight_compression` parameter or wire it to the recovery engine.
- `src-tauri/src/decode/image_loader.rs`: pass the selected NR amount and engine policy into `develop_raw_image`; keep cache keys engine-aware.
- `src-tauri/src/decode/develop.rs`: route raw-domain NR through its engine interface; keep current behavior as the baseline engine.
- `src-tauri/src/render/adjustment_utils.rs`: select base tone mapping from the policy; basic is the candidate default.
- `src-tauri/src/adjustments/capture_sharpening.rs`: add adaptive policy inputs and amount resolution while preserving manual override.
- `src-tauri/src/render/cache_utils.rs` and `src-tauri/src/render/options.rs`: include engine ids/versions in render/thumbnail cache keys.
- `src-tauri/src/export/geometry.rs`: CatmullRom candidate for global export resize after promotion checks.
- `src-tauri/src/app/settings.rs`: add the `engine_selection` settings object, defaults and validation; preserve the exact Lightroom compatibility toggle label elsewhere.
- Frontend settings: expose per-stage override only after policy validation; first ship internal/default selection, then the advanced panel. All new strings require locale updates.

Review-app files (already present): `server.py`, `public/index.html`, `public/style.css`, `public/app.js`, `build_review_data.py`, `manifest.json`, `images/`, `data/review.json`, `SPEC.md`, `REPORT.md`, `README.md`.

Rust unit/integration tests are not added by hand in this repository per `AGENTS.md`; verification uses headless CLI exports, byte checks, metric harnesses and this review page.

## 11. Open items

- Acquire sample RAWs for the six-camera panel; raw.pixls.us was unreachable from the Studio network. Use review-site samples or user-supplied files.
- Confirm a true Bayer RAW sample for iPhone 17 Pro (ProRAW is already demosaiced).
- Name and implement highlight-recovery candidate engines before planning that comparison.
- Decide whether adaptive capture sharpening is a per-photo derived rule or a small set of ISO/texture presets after multi-camera data exists.
- Confirm whether CatmullRom export resize passes its remaining promotion checks.
