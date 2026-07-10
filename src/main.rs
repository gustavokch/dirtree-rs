// dirtree — recursively map a volume's directory tree, sorted by size,
// to help find what's eating your disk space.
//
// Usage:
//   dirtree [PATH] [OPTIONS]
//
// Options:
//   -m, --min-size MB     Hide entries smaller than MB megabytes (default: 0)
//   -d, --depth N         Limit how many levels deep to print (default: unlimited)
//   -x, --cross-devices   Follow directories that live on a different filesystem/volume
//                         (by default dirtree stays on the starting volume, like `du -x`)
//       --files-only-in-dirs  (not a real flag, kept out on purpose — see --help)
//   -h, --help            Show help

use std::cmp::Ordering;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process;

#[cfg(unix)]
use std::os::unix::fs::MetadataExt;

struct Entry {
    name: String,
    size: u64,
    is_dir: bool,
    is_symlink: bool,
    error: Option<String>,
    children: Vec<Entry>,
}

struct Options {
    min_size_bytes: u64,
    max_depth: Option<usize>,
    cross_devices: bool,
}

fn main() {
    let args: Vec<String> = env::args().collect();

    let mut root_arg = ".".to_string();
    let mut min_size_mb: f64 = 0.0;
    let mut max_depth: Option<usize> = None;
    let mut cross_devices = false;

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "-m" | "--min-size" => {
                i += 1;
                if i >= args.len() {
                    eprintln!("Error: {} requires a value (megabytes)", args[i - 1]);
                    process::exit(1);
                }
                min_size_mb = args[i].parse().unwrap_or_else(|_| {
                    eprintln!("Error: invalid number for --min-size: '{}'", args[i]);
                    process::exit(1);
                });
            }
            "-d" | "--depth" => {
                i += 1;
                if i >= args.len() {
                    eprintln!("Error: {} requires a value", args[i - 1]);
                    process::exit(1);
                }
                max_depth = Some(args[i].parse().unwrap_or_else(|_| {
                    eprintln!("Error: invalid number for --depth: '{}'", args[i]);
                    process::exit(1);
                }));
            }
            "-x" | "--cross-devices" => {
                cross_devices = true;
            }
            "-h" | "--help" => {
                print_help();
                return;
            }
            other if other.starts_with('-') => {
                eprintln!("Error: unknown option '{}'. Try --help.", other);
                process::exit(1);
            }
            other => {
                root_arg = other.to_string();
            }
        }
        i += 1;
    }

    let root_path = PathBuf::from(&root_arg);
    if !root_path.exists() {
        eprintln!("Error: path '{}' does not exist", root_arg);
        process::exit(1);
    }

    let root_device = root_device_id(&root_path);

    let opts = Options {
        min_size_bytes: (min_size_mb * 1024.0 * 1024.0) as u64,
        max_depth,
        cross_devices,
    };

    eprintln!("Scanning {} ... (this can take a while for large volumes)", root_path.display());
    let tree = build_tree(&root_path, root_device, &opts);
    eprintln!();

    let display_name = root_arg.clone();
    println!("{} [{}]", display_name, human_size(tree.size));
    if let Some(err) = &tree.error {
        println!("  ! {}", err);
    }

    let visible: Vec<&Entry> = tree
        .children
        .iter()
        .filter(|c| c.size >= opts.min_size_bytes)
        .collect();
    let count = visible.len();
    for (idx, child) in visible.iter().enumerate() {
        print_tree(child, "", idx == count - 1, &opts, 1);
    }

    println!();
    println!("Total: {}", human_size(tree.size));
    if opts.min_size_bytes > 0 {
        println!(
            "(entries smaller than {} are hidden; totals above still include them)",
            human_size(opts.min_size_bytes)
        );
    }
}

/// Get the device id of the root path so we can detect filesystem boundaries.
/// Only meaningful on Unix; returns None elsewhere (cross-device filtering becomes a no-op).
fn root_device_id(path: &Path) -> Option<u64> {
    #[cfg(unix)]
    {
        fs::metadata(path).ok().map(|m| m.dev())
    }
    #[cfg(not(unix))]
    {
        None
    }
}

#[cfg(unix)]
fn device_id(meta: &fs::Metadata) -> u64 {
    meta.dev()
}
#[cfg(not(unix))]
fn device_id(_meta: &fs::Metadata) -> u64 {
    0
}

/// Recursively build the tree, computing each directory's cumulative size
/// from its children. Symlinks are not followed (their own size is counted,
/// not the target's), which avoids infinite loops and double-counting.
fn build_tree(path: &Path, root_device: Option<u64>, opts: &Options) -> Entry {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| path.to_string_lossy().to_string());

    let meta = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) => {
            return Entry {
                name,
                size: 0,
                is_dir: false,
                is_symlink: false,
                error: Some(format!("cannot access: {}", e)),
                children: Vec::new(),
            };
        }
    };

    let is_symlink = meta.file_type().is_symlink();

    if is_symlink {
        // Report the symlink itself; don't follow it (avoids cycles).
        return Entry {
            name,
            size: meta.len(),
            is_dir: false,
            is_symlink: true,
            error: None,
            children: Vec::new(),
        };
    }

    if !meta.is_dir() {
        return Entry {
            name,
            size: meta.len(),
            is_dir: false,
            is_symlink: false,
            error: None,
            children: Vec::new(),
        };
    }

    // Skip descending into a different filesystem/volume unless asked to cross.
    if !opts.cross_devices {
        if let Some(root_dev) = root_device {
            if device_id(&meta) != root_dev {
                return Entry {
                    name,
                    size: 0,
                    is_dir: true,
                    is_symlink: false,
                    error: Some("different filesystem, skipped (use --cross-devices to include)".to_string()),
                    children: Vec::new(),
                };
            }
        }
    }

    let read_dir = match fs::read_dir(path) {
        Ok(rd) => rd,
        Err(e) => {
            return Entry {
                name,
                size: 0,
                is_dir: true,
                is_symlink: false,
                error: Some(format!("cannot read directory: {}", e)),
                children: Vec::new(),
            };
        }
    };

    let mut children = Vec::new();
    let mut total: u64 = 0;
    for entry_result in read_dir {
        let entry = match entry_result {
            Ok(e) => e,
            Err(e) => {
                eprintln!("Warning: error reading an entry in {}: {}", path.display(), e);
                continue;
            }
        };
        let child = build_tree(&entry.path(), root_device, opts);
        total += child.size;
        children.push(child);
    }

    children.sort_by(|a, b| match b.size.cmp(&a.size) {
        Ordering::Equal => a.name.cmp(&b.name),
        other => other,
    });

    Entry {
        name,
        size: total,
        is_dir: true,
        is_symlink: false,
        error: None,
        children,
    }
}

fn print_tree(entry: &Entry, prefix: &str, is_last: bool, opts: &Options, depth: usize) {
    let connector = if is_last { "\u{2514}\u{2500}\u{2500} " } else { "\u{251c}\u{2500}\u{2500} " };
    let suffix = if entry.is_dir {
        "/"
    } else if entry.is_symlink {
        "@"
    } else {
        ""
    };
    print!("{}{}{}{} [{}]", prefix, connector, entry.name, suffix, human_size(entry.size));
    if let Some(err) = &entry.error {
        print!("  ! {}", err);
    }
    println!();

    if let Some(max) = opts.max_depth {
        if depth >= max {
            return;
        }
    }

    let child_prefix = format!("{}{}", prefix, if is_last { "    " } else { "\u{2502}   " });
    let visible: Vec<&Entry> = entry
        .children
        .iter()
        .filter(|c| c.size >= opts.min_size_bytes)
        .collect();
    let count = visible.len();
    for (idx, child) in visible.iter().enumerate() {
        print_tree(child, &child_prefix, idx == count - 1, opts, depth + 1);
    }
}

fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 6] = ["B", "KB", "MB", "GB", "TB", "PB"];
    if bytes == 0 {
        return "0 B".to_string();
    }
    let mut size = bytes as f64;
    let mut unit = 0usize;
    while size >= 1024.0 && unit < UNITS.len() - 1 {
        size /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{} {}", bytes, UNITS[unit])
    } else {
        format!("{:.2} {}", size, UNITS[unit])
    }
}

fn print_help() {
    println!(r#"dirtree — map a directory/volume as a size-sorted tree

USAGE:
    dirtree [PATH] [OPTIONS]

ARGS:
    PATH                    Root directory or volume to scan (default: current directory)

OPTIONS:
    -m, --min-size <MB>     Hide files/folders smaller than <MB> megabytes
    -d, --depth <N>         Only print down to N levels deep
    -x, --cross-devices     Also descend into mounted volumes/network drives found
                            inside PATH (by default, dirtree stays on PATH's filesystem,
                            like `du -x`, so scanning "/" won't wander onto other disks)
    -h, --help              Show this help

NOTES:
    - Entries are sorted largest-first at every level, so the biggest space
      users always show up first — that's usually what you want when
      hunting for what to delete.
    - Symlinks are shown but never followed (avoids infinite loops and
      double-counted sizes); they're marked with '@'.
    - Directories you don't have permission to read are shown with an
      error note instead of stopping the whole scan.

EXAMPLES:
    dirtree                          Scan the current directory
    dirtree /                        Scan the root volume (stays on one filesystem)
    dirtree ~/Downloads -m 10        Only show items 10 MB or larger
    dirtree /data -d 2               Only show two levels deep
    dirtree /mnt/data -x             Also scan mounted drives under /mnt/data
"#);
}
