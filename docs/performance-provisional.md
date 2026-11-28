# Provisional GPUI resource sample

This is an exploratory Windows release-build sample, captured 2026-11-28 after
GPUI automatic scene detection, including Windows media sessions, was added. Each app
was launched separately, warmed up for 10 seconds, then sampled once per second
for 30 seconds. CPU and RAM include the launched process and descendants. GPU
comes from Windows GPU engine counters.

| Build | CPU avg | CPU peak | GPU avg | GPU peak | RAM avg | RAM peak |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Tauri | 0.0% | 0.0% | unavailable | unavailable | 53.2 MiB | 53.2 MiB |
| GPUI | 0.0% | 1.0% | 0.2% | 1.0% | 107.2 MiB | 107.2 MiB |
| GPUI minus Tauri | 0.0 pp | +1.0 pp | unavailable | unavailable | +54.0 MiB | +54.0 MiB |

These values describe default startup on this machine. The sample did not force
a matching page or visibility state, and Tauri's GPU counter was unavailable.
The previously installed AstroDeck process remained open, but the sampler
counts only the process tree launched from each build's executable.
CPU readings round to one decimal place, so 0.0% does not rule out brief low
usage. Average CPU rounded to the same value, GPUI peak CPU was 1.0 percentage
point higher, and GPUI used more RAM. It does not demonstrate a performance
gain. GPUI still lacks Tauri's shader visuals
and several settings and interaction details, so this is not a like-for-like
comparison. Repeat after parity using
[`compare-desktop-performance.ps1`](../scripts/compare-desktop-performance.ps1)
with the same visible page, display size, data, and playback state.

The formatted HTML table is in
[`artifacts/performance-provisional.html`](../artifacts/performance-provisional.html).
