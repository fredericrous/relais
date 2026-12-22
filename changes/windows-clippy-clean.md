Internal: the workspace lints clean on the Windows target (`make lint-windows`), and CI's lint job runs it on Linux, so dead code that only a Windows build reports no longer lands.
