# Numpad

A small on-screen numpad for Windows, written in Rust with Win32 and Direct2D.

It stays on top of other windows and never takes focus, so every key you click goes to the window you were typing in. Holding a key repeats it at your Windows keyboard repeat delay and speed. The window has the usual minimize, maximize and close buttons and scales its keys when resized.

Digits are sent as numpad keys, backspace and enter as their normal keys.

## Download

Grab `numpad.exe` from the [latest release](../../releases/latest). It is a single file with no installer.

## Build

Requires Rust (MSVC toolchain) and the Windows SDK for the resource compiler.

```
cargo build --release
```

`icon.ps1` regenerates `icon.ico`.
