# Provisional GPUI resource sample

This is an exploratory Windows release-build sample, captured 2026-11-28. Each
app was launched separately, warmed up for 5 seconds, then sampled once per
second for 15 seconds. CPU and RAM include the launched process and descendants.
GPU comes from Windows GPU engine counters.

| Build | CPU avg | CPU peak | GPU avg | GPU peak | RAM avg | RAM peak |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Tauri | 0.0% | 0.0% | unavailable | unavailable | 51.5 MiB | 51.6 MiB |
| GPUI | 1.2% | 2.0% | 0.6% | 1.0% | 90.7 MiB | 93.4 MiB |
| GPUI minus Tauri | +1.2 pp | +2.0 pp | unavailable | unavailable | +39.2 MiB | +41.8 MiB |

These values describe the apps' default startup state on this machine. The
sample did not force a matching page or visibility state, and Tauri's GPU
counter was unavailable. GPUI also still lacks screens and visuals from Tauri.
The results therefore do not establish a like-for-like performance comparison;
the recorded startup sample shows higher GPUI CPU and RAM use. Repeat the
comparison after parity using
[`compare-desktop-performance.ps1`](../scripts/compare-desktop-performance.ps1)
with the same visible page, display size, data, and playback state.

The raw HTML table is in [`artifacts/performance-provisional.html`](../artifacts/performance-provisional.html).
