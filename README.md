<img src="crates/app/assets/logo/hubbub.svg" width="128" alt="">

# Hubbub

A native chat app for Twitch in Rust and [GPUI](https://www.gpui.rs).

- `crates/core`: connections, emotes, badges, logs, sign-in and moderation. No UI, so mobile can use it later.
- `crates/app`: the desktop app.
- `crates/player`: Twitch's web player with its own saved sign-in. On macOS the app shows it beside the chats; elsewhere it is a window and process of its own.
- `crates/player_link`: how the player behaves in either place, and the messages between it and the app.
- `crates/stress`: the frame-rate test from step 1.

## Run

    cargo build --release -p player    # not needed on macOS
    cargo run --release -p app

On macOS, build a real app instead. Notifications only work from there:

    ./scripts/bundle-macos.sh
    open target/Hubbub.app

On Windows, install these once in PowerShell, then open a new window. Visual Studio's build
tools bring the compiler and the Windows SDK:

    winget install Git.Git
    winget install Rustlang.Rustup
    winget install Microsoft.VisualStudio.2022.BuildTools --override "--wait --passive --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"

GPUI needs Rust 1.100 or newer; `rustup update` brings an older one up to date.

Then build both programs and start the app:

    cargo build --release -p app -p player
    .\target\release\hubbub.exe

Reading works without an account. To write or moderate, sign in under Settings, Account.
Signing in there covers the player too, so Turbo and subscriptions count. The player keeps
its cookies apart from every browser's.

A fork should register its own app at <https://dev.twitch.tv/console> (client type
**Public**, redirect `http://localhost:3000`) and change `CLIENT_ID` in
`crates/core/src/auth.rs`.

## Share

On Windows, this builds `target\HubbubSetup-<version>.exe`, which installs Hubbub for one
user without asking for an administrator. It isn't signed, so Windows warns about it on other
computers. It needs Inno Setup:

    winget install JRSoftware.InnoSetup
    .\scripts\bundle-windows.ps1

On a Mac, this builds `target/Hubbub-<version>.dmg`, signed and approved by Apple. The script
says what it needs:

    HUBBUB_NOTARY=<profile> ./scripts/dmg-macos.sh

The version is the one in `Cargo.toml`, and for macOS also in `scripts/bundle-macos.sh`.

## Test

    cargo test --workspace

To try writing and moderating without touching Twitch, start a stand-in and point the app at it:

    cargo run --release -p chat_core --example mock_twitch -- 7788 3
    CHAT_MOCK=7788 CHAT_HOME=/tmp/chat-test cargo run --release -p app

In PowerShell the second line is:

    $env:CHAT_MOCK="7788"; $env:CHAT_HOME="$env:TEMP\chat-test"; .\target\release\hubbub.exe

The app's name and ID are set in `crates/core/src/lib.rs`, `scripts/bundle-macos.sh` and
`scripts/hubbub.iss`.

The icons come from `scripts/make-icons.py`; run it on a Mac after changing the logo.
