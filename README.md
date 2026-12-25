# Chat (working title)

A native Twitch chat app in Rust and [GPUI](https://www.gpui.rs).

- `crates/core`: connections, emotes, badges, logs, sign-in and moderation. No UI, so mobile can use it later.
- `crates/app`: the desktop app.
- `crates/player`: Twitch's player in a window and process of its own, with its own saved sign-in.
- `crates/player_link`: the messages between the app and the player.
- `crates/stress`: the frame-rate test from step 1.

## Run

    cargo build --release -p player
    cargo run --release -p app

On macOS, build a real app instead. Notifications only work from there:

    ./scripts/bundle-macos.sh
    open target/Chat.app

Reading works without an account. To write or moderate, register an app at
<https://dev.twitch.tv/console> (client type **Public**, redirect
`http://localhost:3000`) and paste its client ID under Settings, Account.

The player needs no client ID. Sign in to Twitch in its window (Settings, Account) so
Turbo and subscriptions count. Its cookies are kept apart from every browser's.

## Test

    cargo test --workspace

To try writing and moderating without touching Twitch, start a stand-in and point the app at it:

    cargo run --release -p chat_core --example mock_twitch -- 7788 3
    CHAT_MOCK=7788 CHAT_HOME=/tmp/chat-test cargo run --release -p app

The app's name is set in `crates/core/src/lib.rs` and `scripts/bundle-macos.sh`.
