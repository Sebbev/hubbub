# Build Hubbub on Linux

On Fedora, Ubuntu or Debian with an Intel or AMD chip, the
[ready-made packages](https://hubbub.chat/download/#linux) are easier. Other systems with such a
chip can use the [Flatpak](https://github.com/Sebbev/hubbub/releases/latest/download/hubbub.flatpak).
Build it yourself to change something, or for ARM, which nobody has tried yet.

## 1. Install what it needs

The first line is for building. The second is for running it: the stream player, and drawing
with Vulkan.

**Fedora**

    sudo dnf install git gcc dbus-devel fontconfig-devel libxkbcommon-x11-devel gtk3-devel webkit2gtk4.1-devel
    sudo dnf install gstreamer1-plugin-openh264 gstreamer1-plugins-good gstreamer1-plugins-bad-free mesa-vulkan-drivers xdg-utils

**Ubuntu and Debian**

    sudo apt install git curl build-essential pkg-config libdbus-1-dev libfontconfig-dev libxkbcommon-x11-dev libgtk-3-dev libwebkit2gtk-4.1-dev
    sudo apt install gstreamer1.0-libav gstreamer1.0-plugins-good gstreamer1.0-plugins-bad libvulkan1 mesa-vulkan-drivers xdg-utils

**Arch**

    sudo pacman -Syu --needed git base-devel dbus fontconfig libxkbcommon-x11 gtk3 webkit2gtk-4.1
    sudo pacman -S --needed gst-libav gst-plugins-good gst-plugins-bad vulkan-icd-loader xdg-utils

Arch has a Vulkan driver for each kind of graphics card, such as `vulkan-radeon`,
`vulkan-intel` or `nvidia-utils`. Install yours if you don't have it.

**openSUSE Tumbleweed**

    sudo zypper install git gcc dbus-1-devel fontconfig-devel libxkbcommon-x11-devel gtk3-devel 'pkgconfig(webkit2gtk-4.1)'
    sudo zypper install gstreamer-plugins-good gstreamer-plugins-bad gstreamer-plugins-libav libvulkan1 xdg-utils

**Something else:** look for the same things under your system's names: a C compiler,
pkg-config, and the development files for D-Bus, Fontconfig, libxkbcommon-x11, GTK 3 and
WebKitGTK 4.1.

Hubbub also needs Rust 1.100 or newer. If your system's is older, get it from
<https://rustup.rs>. `rustup update` brings one from there up to date.

## 2. Build

    git clone https://github.com/Sebbev/hubbub.git
    cd hubbub
    git checkout v0.6.1
    cargo build --release --locked -p app -p player

The third line picks a [released version](https://github.com/Sebbev/hubbub/releases). Leave it
out for the newest code, which is less tested. The first build takes a while and several
gigabytes of disk.

Try it before you install it:

    ./target/release/hubbub

## 3. Install

This puts it in `/usr/local`, with a launcher in the menu:

    sudo install -Dm755 -t /usr/local/lib/hubbub target/release/hubbub target/release/player
    sudo mkdir -p /usr/local/bin
    sudo ln -sf ../lib/hubbub/hubbub /usr/local/bin/hubbub
    sudo install -Dm644 -t /usr/local/share/applications scripts/hubbub.desktop
    sudo install -Dm644 -t /usr/local/share/icons/hicolor/scalable/apps crates/app/assets/logo/hubbub.svg

The two programs must stay in the same folder, since `hubbub` starts `player` from there.

If you want an `.rpm` or `.deb` instead, `./scripts/bundle-linux.sh` makes one. It says what it
needs. `./scripts/bundle-linux.sh flatpak` makes a Flatpak.

## Update

Hubbub tells you when there is a new version. Quit it, also from the tray, and then, with the
new version's number:

    git fetch --tags
    git checkout v<version>
    cargo build --release --locked -p app -p player

Then install it again as above.

## Remove

    sudo rm -r /usr/local/lib/hubbub
    sudo rm /usr/local/bin/hubbub /usr/local/share/applications/hubbub.desktop
    sudo rm /usr/local/share/icons/hicolor/scalable/apps/hubbub.svg

Your settings and logs stay, in `~/.config/hubbub` and `~/.local/share/hubbub`.

## If something is wrong

- **It asks you to sign in every time:** Hubbub keeps the sign-in in your desktop's password
  store. GNOME and KDE have one. On other desktops, install one with Secret Service, such as
  `gnome-keyring`.
- **The stream doesn't play:** check the GStreamer packages above. Streams are H.264 and AAC.
- **No window opens:** check that Vulkan works, for example with `vulkaninfo --summary`.
  If the terminal says `failed to resolve font`, install a common font, such as DejaVu Sans.
- **There is no tray icon:** GNOME needs an extension for tray icons, such as AppIndicator.

If that doesn't help, [open an issue](https://github.com/Sebbev/hubbub/issues) with your system,
your desktop and what the terminal said.
