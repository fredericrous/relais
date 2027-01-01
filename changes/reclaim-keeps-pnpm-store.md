`greenlift programme reclaim`, by hand or from the tick, no longer runs `pnpm
store prune`: the prune deleted store files with one hard link, such as
esbuild's `bin/esbuild`, and offline installs then failed. The other tool cache
cleaners run as before.
