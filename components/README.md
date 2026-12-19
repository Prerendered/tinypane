# components

The component packages that ship with TinyPane (clock, CPU usage, weather, …) and the
example package developers start from. One folder per package: a manifest plus Luau source.

- A built-in is an ordinary package. It runs in the component host, declares its
  permissions in its manifest and gets nothing an outside package could not get.
- Folder names are kebab-case and match the package id in the manifest.
- Not here: Rust code. What a package needs from the PC comes from a data source in
  `crates/core`.
