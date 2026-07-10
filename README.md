# dirtree

A small Rust CLI that recursively maps a directory (or a whole volume) as a
tree, sorted largest-first at every level, to help you find what's eating
your disk space.

## Build

Requires the Rust toolchain (https://rustup.rs).

```bash
cargo build --release
```

The binary will be at `target/release/dirtree`. Optionally install it:

```bash
cargo install --path .
```

## Usage

```
dirtree [PATH] [OPTIONS]

ARGS:
    PATH                    Root directory or volume to scan (default: current directory)

OPTIONS:
    -m, --min-size <MB>     Hide files/folders smaller than <MB> megabytes
    -d, --depth <N>         Only print down to N levels deep
    -x, --cross-devices     Also descend into mounted volumes/network drives found
                            inside PATH (by default dirtree stays on PATH's filesystem,
                            like `du -x`, so scanning "/" won't wander onto other disks)
    -h, --help              Show help
```

## Examples

```bash
dirtree                     # scan the current directory
dirtree /                   # scan the whole root volume (stays on one filesystem)
dirtree ~/Downloads -m 10   # only show items 10 MB or larger
dirtree /data -d 2          # only show two levels deep
dirtree /mnt/data -x        # also scan mounted drives under /mnt/data
```

## Notes

- Sizes are computed bottom-up: a directory's size is the sum of everything
  inside it, so you can see at a glance which folders are the real
  space hogs.
- Symlinks are shown (marked `@`) but never followed, which avoids
  infinite loops and double-counting.
- If a folder can't be read (permissions, etc.), dirtree notes the error
  inline and keeps scanning everything else rather than aborting.
