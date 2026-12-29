#!/bin/bash
# Made by bundle-linux.sh, which passes the version and the file to make.
set -euo pipefail
version=$1 package=$2
# Belongs to hubbub.chat. Changing it loses everyone's settings and logs.
id=chat.hubbub.Hubbub
app=target/flatpak/app
rm -rf "$app" target/flatpak/repo
flatpak build-init "$app" "$id" org.gnome.Sdk org.gnome.Platform 50

files=$app/files
install -Dm755 -t "$files/bin" target/rpm/hubbub target/rpm/player
install -Dm644 crates/app/assets/logo/hubbub.svg \
  "$files/share/icons/hicolor/scalable/apps/$id.svg"
install -Dm644 LICENSE "$files/share/licenses/$id/LICENSE.txt"
install -Dm644 -t "$files/share/licenses/$id" target/LICENSES-OTHERS.txt
mkdir -p "$files/share/applications"
sed "/^#/d; s/^\(Icon\|StartupWMClass\)=.*/\1=$id/" scripts/hubbub.desktop \
  > "$files/share/applications/$id.desktop"

# What it may use outside its sandbox: the network, windows, sound, the graphics card,
# and the desktop's password store, notifications and tray. No files.
flatpak build-finish "$app" --command=hubbub \
  --share=network --share=ipc --socket=wayland --socket=fallback-x11 \
  --socket=pulseaudio --device=dri \
  --talk-name=org.freedesktop.secrets \
  --talk-name=org.freedesktop.Notifications \
  --talk-name=org.kde.StatusNotifierWatcher
flatpak build-export --subject="Hubbub $version" target/flatpak/repo "$app" stable
# Tells Flatpak where to get GNOME's libraries.
flatpak build-bundle target/flatpak/repo "$package" "$id" stable \
  --runtime-repo=https://dl.flathub.org/repo/flathub.flatpakrepo
