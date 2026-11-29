# GPUI migration resource comparison

This simultaneous Windows process-tree sample was captured on 2026-11-29 at
20:29 +01:00. Both visible Home windows showed the same Windows media session,
`Born Under a Bad Sign` by Jimi Hendrix, Gothenburg Overcast weather at 1°C,
the clock, waveform, and transport controls. Both client areas measured
1920×720 at 96 DPI. Tauri ran on DISPLAY1 and GPUI on DISPLAY2.

| Scenario | Build | CPU avg | CPU peak | GPU avg | GPU peak | RAM avg | RAM peak |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Home, matched media | Tauri | 6.5% | 7.0% | 10.5% | 18.0% | 431.7 MiB | 432.6 MiB |
| Home, matched media | GPUI | 0.4% | 2.0% | 1.0% | 1.0% | 123.1 MiB | 123.4 MiB |
| GPUI minus Tauri | — | -6.1 pp | -5.0 pp | -9.5 pp | -17.0 pp | -308.6 MiB | -309.2 MiB |

The sampler used a 10-second warmup and 30 one-second samples, attaching to the
existing Tauri PID 29132 and GPUI PID 34820. Tauri was the installed build dated
2026-10-26. GPUI was the release build of commit `ce7e9dc`. The
[HTML report](../artifacts/performance-home-comparison.html) records the
scenario, process IDs, capture time, and rounded readings.

Measurements include each app's process tree. Tauri includes WebView2 child
processes; GPUI is native. CPU is normalized by logical processor count. GPU
values are driver-dependent summed engine utilization, capped at 100%. Working
set sums may count shared pages more than once. One-second samples can miss brief
spikes and short-lived children. The windows stayed visible on separate
monitors, but Tauri's animated WebGL background differs from GPUI's cached
native color field and particles. These results compare the measured builds and
workload; they do not isolate framework cost or prove a general performance
gain.

The [sampler](../scripts/compare-desktop-performance.ps1) can attach to two
running process trees, measure them simultaneously, and record a scenario note.
