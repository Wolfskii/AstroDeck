# Provisional GPUI resource sample

This is an exploratory Windows release-build sample, captured 2026-11-28 after
the GPUI AI status and network speed test screens were added. Each app was
launched separately, warmed up for 10 seconds, then sampled once per second for
30 seconds. CPU and RAM include the launched process and descendants. GPU comes
from Windows GPU engine counters.

| Build | CPU avg | CPU peak | GPU avg | GPU peak | RAM avg | RAM peak |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Tauri | 0.0% | 1.0% | unavailable | unavailable | 53.2 MiB | 53.2 MiB |
| GPUI | 0.0% | 0.0% | 0.0% | 0.0% | 86.4 MiB | 86.8 MiB |
| GPUI minus Tauri | 0.0 pp | -1.0 pp | unavailable | unavailable | +33.2 MiB | +33.6 MiB |

These values describe the apps' default startup state on this machine. The
sample did not force a matching page or visibility state, and Tauri's GPU
counter was unavailable. GPUI still lacks embedded custom websites, animated
backgrounds, and other Tauri screens and visuals.
The results therefore do not establish a like-for-like performance comparison;
the sample shows similar low CPU readings and higher GPUI RAM use. Repeat the
comparison after parity using
[`compare-desktop-performance.ps1`](../scripts/compare-desktop-performance.ps1)
with the same visible page, display size, data, and playback state.

The raw HTML table is in [`artifacts/performance-provisional.html`](../artifacts/performance-provisional.html).
