<img src="crates/app/assets/logo/hubbub.svg" width="128" alt="">

# Hubbub

A native chat app for Twitch, for viewers, moderators and streamers. Written in Rust with
[GPUI](https://www.gpui.rs), for Windows, macOS and Linux. More at [hubbub.chat](https://hubbub.chat).

Use it as just a chat, or open the stream beside it when you want to.

![Two chats side by side, with one message picked and the keys that act on it](site/src/lib/assets/target.png)

- **Chat:** tabs, split views and windows you drag into place, with emotes from Twitch, BetterTTV, FrankerFaceZ and 7TV.
  An emote picker, mentions you can answer from one place, search, saved logs, your own commands, and a list of who is live.
- **Watch, if you like:** Twitch's own player, beside the chats or, on Windows, in a window of its own.
  On Linux it always has its own window.
  Nothing plays until you open it.
- **Moderate:** pick a message and time out, ban, remove or undo with single keys. AutoMod holds
  and unban requests from all your channels are in one queue. Write private notes about people,
  saved on your own computer.
- **Stream:** change title, category and chat modes, follow what happens in one list, and run
  ads, raids, shoutouts, polls and predictions. Streamer mode hides private things while OBS runs.

**[Download for Windows](https://github.com/Sebbev/hubbub/releases/latest)**,
**[Mac](https://github.com/Sebbev/hubbub/releases/latest/download/Hubbub.dmg)** (Apple chips, M1 or newer),
**[Fedora](https://github.com/Sebbev/hubbub/releases/latest/download/hubbub.rpm)** or
**[Ubuntu](https://github.com/Sebbev/hubbub/releases/latest/download/hubbub.deb)**

It is an early version. Windows may warn that the publisher is unknown: choose "More info", then
"Run anyway". On a Mac with an Intel chip you build it yourself.

On Linux, install the package from the folder it is in. There is one for Fedora 44 and 45,
and one for Ubuntu 24.04, 26.04 and 26.10 and Debian 13:

    sudo dnf install ./hubbub.rpm    # Fedora
    sudo apt install ./hubbub.deb    # Ubuntu and Debian

For a newer version, quit Hubbub, also from the tray, and do the same with the new file.
Settings and logs stay, also if you remove Hubbub. The packages aren't signed.

For other kinds of Linux there is a
**[Flatpak](https://github.com/Sebbev/hubbub/releases/latest/download/hubbub.flatpak)**, tried on
Fedora, Arch, openSUSE Tumbleweed and Ubuntu 26.04. On Ubuntu 24.04, use the .deb instead: the
Flatpak has no tray icon or notifications there. Streamer mode can't turn on by itself in it.
If Flatpak asks to add Flathub, answer yes. It gets what Hubbub needs from there.
You can also [build Hubbub yourself](BUILD-LINUX.md).

    flatpak install --user ./hubbub.flatpak

The downloads need a 64-bit Intel or AMD computer.

## Parts

- `crates/core`: connections, emotes, badges, logs, sign-in and moderation. No UI, so mobile can use it later.
- `crates/app`: the desktop app.
- `crates/player`: Twitch's web player with its own saved sign-in. The app shows it beside the chats; on Windows it can also be a window and process of its own, and on Linux it always is.
- `crates/player_link`: how the player behaves in either place, and the messages between it and the app.
- `crates/stress`: a frame-rate test with thousands of messages.
- `site`: the website.

## Run

On Linux, [this guide](BUILD-LINUX.md) says what to install first on Fedora, Ubuntu, Arch and
openSUSE, and how to add Hubbub to the menu.

GPUI needs Rust 1.100 or newer; `rustup update` brings an older one up to date.

Then build both programs and start the app:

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
computers. It needs Inno Setup, and cargo-about for the list of licenses:

    winget install JRSoftware.InnoSetup
    cargo install --locked --features cli cargo-about
    .\scripts\bundle-windows.ps1

On a Mac, this builds `target/Hubbub-<version>.dmg`, signed and approved by Apple. The script
says what it needs:

    HUBBUB_NOTARY=<profile> ./scripts/dmg-macos.sh

On Fedora this builds `target/hubbub-<version>-1.x86_64.rpm`, and on Ubuntu
`target/hubbub_<version>_amd64.deb`. The script says what it needs, and why to run it on
an old version of either:

    ./scripts/bundle-linux.sh

With `flatpak` after its name it builds `target/hubbub-<version>-x86_64.flatpak`, for any
Linux that has Flatpak.

The version is the one in `Cargo.toml`, and for macOS also in `scripts/bundle-macos.sh`.

Hubbub looks for newer versions among this repository's releases. On Windows it can install
them itself, but only if the installer is signed with the release key, whose public half is in
`crates/core/release.pub`. `scripts\release-windows.ps1` builds and signs one, and says how to
make the key the first time.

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

## Contribute

Bug reports and ideas are welcome as issues. Please open one before starting on a larger
change. Run `cargo fmt --all` and the tests before sending a pull request. Try sending and
moderating against the stand-in, not in someone's real chat.

Security problems go [here](SECURITY.md) instead.

## License

[GPL-3.0](LICENSE). The icons are from [Lucide](https://lucide.dev), under
[their own license](crates/app/assets/icons/LICENSE).

Hubbub isn't made or endorsed by Twitch. Twitch is a trademark of Twitch Interactive, Inc.
