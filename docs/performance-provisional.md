# Provisional GPUI resource sample

This Windows release-build sample was captured on 2026-11-28 at 20:39 +01:00.
Both apps launched into their default Home/idle startup path on the same machine,
display, and account data. Each received a 10-second warmup followed by 30
one-second samples. GPUI is still visually incomplete, including the missing
Tauri WebGL scene effects, so this idle comparison is limited and does not
establish a general performance gain.

| Build | CPU avg | CPU peak | GPU avg | GPU peak | RAM avg | RAM peak |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Tauri | 0.0% | 0.0% | unavailable | unavailable | 53.3 MiB | 53.5 MiB |
| GPUI | 0.0% | 0.0% | 0.0% | 0.0% | 115.2 MiB | 115.3 MiB |
| GPUI minus Tauri | 0.0 pp | 0.0 pp | unavailable | unavailable | +61.9 MiB | +61.8 MiB |

CPU and RAM include the launched process tree. GPU comes from Windows GPU
engine counters: no Tauri engine values were exposed by this driver, so GPU
usage cannot be compared. Rounded CPU readings do not prove zero use. GPUI used
61.9 MiB more average RAM in this sample. The installed AstroDeck and Spotify
processes remained open but were excluded from each measured tree. The sampler
can miss brief child processes and one-second spikes, and working-set sums may
double-count shared pages.

The [generated HTML report](../artifacts/performance-home-comparison.html)
contains the full table and capture details. Reproduce with
[`compare-desktop-performance.ps1`](../scripts/compare-desktop-performance.ps1)
using the release binaries and the same visible page, display size, account,
and playback state. Repeat after parity, especially for active music playback.

