# Lightroom compatibility layer review

This repository is the RapidRAW fork for the Lightroom migration. The compatibility layer work lives on `fork/lr-baseline-parity`.

## Scope

- Setting label: **Lightroom compatibility layer** (Settings -> Processing -> Preprocessing).
- Raw-only display-path compatibility behaviour is gated by `lightroom_compatibility > 0.5`.
- Compatibility code: baseline exposure, vibrance, extended per-channel curves, highlight handling, and DCP/ACR3 profile plumbing.
- Reference: [rapidraw_lightroom_compatibility_report.md](rapidraw_lightroom_compatibility_report.md) and [baseline_compensation_report.md](baseline_compensation_report.md).

## Current validation state

Five Sony A7 III proof images against Lightroom Classic neutral PNG exports at 2000 px long edge:

| Configuration | Mean MAE | Exact pixels | Within 10 |
|---|---:|---:|---:|
| Compatibility off | 10.5544 | 0.5926% | - |
| Compatibility on, neutral baseline | 1.8534 | 1.764% | 96.116% |
| Neutral + scene shoulder 0.80/0.17 | 1.8204 | - | - |

Per-image MAE with the 0.80/0.17 shoulder: 03 1.562, 10 1.715, 15 2.274, 16 1.428, 22 2.123.

## Known open issues

1. Highlights still clip more than Lightroom on image 15 (R 3.14% vs 1.44%) and image 22 (R 22.7% vs 18.78%).
2. The scene shoulder (start 0.80, range 0.17) is currently the only post-decode highlight change; the underlying `Highlights` reconstruction may still limit headroom.
3. The branch is not at pixel parity; target is 100% match on the proof set before widening beyond five images.
4. The DCP/ACR3 modules are wired but DCP modes scored worse than no DCP on the neutral reference.

## Build and export check

```sh
cd src-tauri
cargo build --bin RapidRAW
target/debug/RapidRAW export <input.arw> --output <out.png> --format png --adjustments <baseline.json> --resize-long-edge 2000
```
