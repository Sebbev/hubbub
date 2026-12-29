# Made into a package by bundle-linux.sh, which passes repo and version.

# The programs are built already, without notes for debuggers.
%global debug_package %{nil}
%global _build_id_links none
%global source_date_epoch_from_changelog 0

Name: hubbub
Version: %{version}
Release: 1
Summary: Native chat app for Twitch
License: GPL-3.0-only
URL: https://hubbub.chat

# rpmbuild finds the libraries that the programs are linked to. These are only
# looked for once they run.
Requires: hicolor-icon-theme
Requires: vulkan-loader
Requires: xdg-utils
Recommends: mesa-vulkan-drivers
# For the player: streams are H.264 and AAC. The first is asked for by what it does,
# since other sources than Fedora have it in another package.
Requires: gstreamer1(element-openh264dec)()(64bit)
Requires: gstreamer1-plugins-bad-free
Requires: gstreamer1-plugins-good

%description
A native chat app for Twitch, for viewers, moderators and streamers, with tabs,
split views, emotes, saved logs and tools for moderating. Twitch's own player can
be open beside it.

%install
# The app looks for the player next to its own real place, and that name is too
# general for /usr/bin.
install -Dm755 -t %{buildroot}%{_libdir}/hubbub %{repo}/target/rpm/hubbub %{repo}/target/rpm/player
mkdir -p %{buildroot}%{_bindir}
ln -s ../%{_lib}/hubbub/hubbub %{buildroot}%{_bindir}/hubbub
install -Dm644 -t %{buildroot}%{_datadir}/applications %{repo}/scripts/hubbub.desktop
install -Dm644 -t %{buildroot}%{_datadir}/icons/hicolor/scalable/apps %{repo}/crates/app/assets/logo/hubbub.svg
install -Dm644 %{repo}/LICENSE %{buildroot}%{_datadir}/licenses/hubbub/LICENSE.txt
install -Dm644 -t %{buildroot}%{_datadir}/licenses/hubbub %{repo}/target/LICENSES-OTHERS.txt

%files
%{_bindir}/hubbub
%{_libdir}/hubbub
%{_datadir}/applications/hubbub.desktop
%{_datadir}/icons/hicolor/scalable/apps/hubbub.svg
%license %{_datadir}/licenses/hubbub
