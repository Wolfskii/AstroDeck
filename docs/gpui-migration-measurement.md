# GPUI migration resource comparison

The GPUI port is a separate native application and is not yet at full feature
or visual parity with Tauri. This Windows release-build sample measures both
apps on their default Home/idle startup path using the same machine, display,
account data, and 10-second warmup followed by 30 one-second samples. The Home
surfaces are still not visually equivalent because GPUI does not reproduce
Tauri's WebGL scene effects.

| Scenario | Build | CPU avg | CPU peak | GPU avg | GPU peak | RAM avg | RAM peak |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Home idle | Tauri | 0.0% | 0.0% | unavailable | unavailable | 53.3 MiB | 53.5 MiB |
| Home idle | GPUI | 0.0% | 0.0% | 0.0% | 0.0% | 115.2 MiB | 115.3 MiB |
| GPUI minus Tauri | — | 0.0 pp | 0.0 pp | unavailable | unavailable | +61.9 MiB | +61.8 MiB |

The sample was captured on 2026-11-28 at 20:39 +01:00. CPU and resident
memory include each launched process tree. GPU uses Windows GPU-engine counters;
the driver did not expose Tauri engine values, so the GPU columns cannot be
compared. CPU readings are rounded to one decimal place; the 0.0% readings do
not establish zero work. This run shows no measurable idle CPU difference and
higher GPUI memory use. It does not show a general performance gain.

The [captured HTML report](../artifacts/performance-home-comparison.html)
contains the generated table. Reproduce with:

```powershell
./scripts/compare-desktop-performance.ps1 `
  -TauriExecutable ./src-tauri/target/release/astrodeck.exe `
  -GpuiExecutable ./apps/astrodeck-gpui/target/release/astrodeck-gpui.exe `
  -WarmupSeconds 10 -Seconds 30 `
  -OutputPath ./artifacts/performance-home-comparison.html
```

The sampler launches each build separately and counts only that launched
process tree; it excludes the already running installed Tauri and Spotify
processes. Summed working sets can count shared pages more than once, GPU
counters are driver-dependent, and one-second samples can miss short spikes.
Measure the same active page and playback state after full visual and feature
parity before drawing conclusions about active-workload performance.
