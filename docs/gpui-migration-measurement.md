# GPUI migration measurements

The GPUI port is implemented as a separate native application, but it has not
reached feature or visual parity with the published Tauri build. This
single-run Windows release sample is exploratory, not evidence of a general
performance improvement. See the [sample notes](performance-provisional.md)
for the machine, capture conditions, and interpretation limits.

| Scenario | Build revision | Mean CPU | Peak CPU | Mean GPU | Peak GPU | Mean RAM | Peak RAM |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Default startup | Tauri | 0.0% | 1.0% | unavailable | unavailable | 54.0 MiB | 54.1 MiB |
| Default startup | GPUI | 0.0% | 0.0% | 0.0% | 0.0% | 105.4 MiB | 105.4 MiB |
| GPUI minus Tauri | — | 0.0 pp | -1.0 pp | unavailable | unavailable | +51.4 MiB | +51.3 MiB |

The GPU engine counter was unavailable for Tauri; GPUI's zero is a reported
counter value and should not be interpreted as equivalent coverage. CPU values
are rounded to one decimal place. The runs used separate 10-second warmups and
30-second samples. They did not match page, visibility, or active integration
state, so compare neither visual workload nor GPU performance from this table.
GPUI used more memory in this sample. The already running installed AstroDeck
process was not included in either launched process tree.

For a useful before/after comparison, build both apps in release mode and sample
matching Home idle, active music, and Performance scenarios with the same
display, window size, visibility, data, and playback state. Repeat each run and
record both commit revisions. Use the process-tree sampler:

```powershell
./scripts/compare-desktop-performance.ps1 `
  -TauriExecutable ./src-tauri/target/release/astrodeck.exe `
  -GpuiExecutable ./apps/astrodeck-gpui/target/release/astrodeck-gpui.exe `
  -WarmupSeconds 10 -Seconds 60 `
  -OutputPath ./artifacts/performance-comparison.html
```

The sampler reports average and peak CPU, GPU engine utilization, and resident
memory for each process tree. GPU counters may be unavailable depending on the
driver. Process-tree snapshots can miss short-lived children and CPU consumed
before a child is observed. Memory sums working sets, so shared pages can be
counted more than once.
