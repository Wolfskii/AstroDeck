# GPUI migration measurement

The GPUI port is not yet implemented. Do not treat the existing debug executable
as a release baseline or compare it against a release build.

On the same Windows machine, build both versions in release mode, use the same
window size, display, scaling, preferences, scene and connected services, and
let each settle before sampling. Measure at least idle Home, active music and
the performance view separately. Repeat each run and report the results and
the build revisions; do not compare an idle window to an active one.

For each run, start the app normally, find the main process ID, then run:

```powershell
.\scripts\measure-process.ps1 -RootProcessId <PID> -Seconds 60
```

The script samples the process and its current descendants. CPU is the mean
percentage of total logical CPU capacity. Memory is the sum of working sets;
shared pages can therefore be counted more than once. GPU is the sum of
Windows GPU engine utilization counters for the process tree, so it can
exceed 100% and is not a percentage of the whole GPU. A missing GPU counter
is reported as unavailable, not zero. Process-tree snapshots can miss
short-lived children and CPU consumed before a child is first observed.
Measurements include sampler overhead when sampling the sampler itself.

| Scenario | Version / revision | Mean CPU (% total capacity) | Mean / peak working set (MiB) | Mean GPU engine sum (%) |
| --- | --- | ---: | ---: | ---: |
| Home idle | Tauri | Not measured | Not measured | Not measured |
| Home idle | GPUI | Not implemented | Not implemented | Not implemented |

The existing app also has tray, startup, autostart, plugins, settings, Spotify,
YouTube Music, system media, Teams, weather, websites, visualizers and update
flows. Parity requires exercising these on supported platforms, comparing
screenshots and interactions, and retaining existing user data. GPUI rendering
alone does not replace the embedded website capability.
