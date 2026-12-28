# AccessKit macOS adapter

This is the macOS adapter for [AccessKit](https://accesskit.dev/). It exposes an AccessKit accessibility tree through the Cocoa `NSAccessibility` protocol.

## Known issues

- The selected state of ListBox items is not reported ([#520](https://github.com/AccessKit/accesskit/issues/520))

## This copy

This is accesskit_macos 0.26.3 from [crates.io](https://crates.io/crates/accesskit_macos/0.26.3), which GPUI 0.3 needs.

- **Changed:** `src/subclass.rs` is the file from 0.27.3. It has the fix for [AccessKit/accesskit#823](https://github.com/AccessKit/accesskit/issues/823), a crash on Macs with a Touch Bar when a window closes.
- **Added:** the license files and `AUTHORS`, from AccessKit's repository.
- **Left out:** the changelog and the package's own `Cargo.lock`.

It can go, along with its entry in Hubbub's `Cargo.toml`, once GPUI uses accesskit_macos 0.27.2 or newer.
