#!/bin/bash
# Makes the package for Ubuntu out of the programs in target/rpm. bundle-linux.sh runs it.
set -euo pipefail
version=$1
package=$2
root=target/deb/hubbub
rm -rf target/deb
# The app looks for the player next to its own real place, and that name is too
# general for /usr/bin.
install -Dm755 -t "$root/usr/lib/hubbub" target/rpm/hubbub target/rpm/player
mkdir -p "$root/usr/bin" "$root/DEBIAN" target/deb/debian
ln -s ../lib/hubbub/hubbub "$root/usr/bin/hubbub"
install -Dm644 -t "$root/usr/share/applications" scripts/hubbub.desktop
install -Dm644 -t "$root/usr/share/icons/hicolor/scalable/apps" crates/app/assets/logo/hubbub.svg
install -Dm644 -t "$root/usr/share/doc/hubbub" target/LICENSES-OTHERS.txt
install -Dm644 LICENSE "$root/usr/share/doc/hubbub/LICENSE.txt"
cat > "$root/usr/share/doc/hubbub/copyright" <<'END'
Hubbub is under the GPL, version 3 only: see LICENSE.txt here. The parts by others
that it includes, and their licenses, are in LICENSES-OTHERS.txt.
Source: https://github.com/Sebbev/hubbub
END

# The libraries that the programs are linked to. It wants a source package around it.
echo "Source: hubbub" > target/deb/debian/control
libraries=$(cd target/deb && dpkg-shlibdeps -O hubbub/usr/lib/hubbub/* | sed -n 's/^shlibs:Depends=//p')
[[ -n $libraries ]]
# The rest are only looked for once the programs run. The ones for GStreamer are for the
# player: streams are H.264 and AAC.
cat > "$root/DEBIAN/control" <<END
Package: hubbub
Version: $version
Architecture: amd64
Maintainer: Hubbub (https://github.com/Sebbev/hubbub/issues)
Section: net
Priority: optional
Homepage: https://hubbub.chat
Installed-Size: $(du -sk "$root/usr" | cut -f1)
Depends: $libraries, ca-certificates, libvulkan1, libwayland-client0, xdg-utils, gstreamer1.0-libav, gstreamer1.0-plugins-good, gstreamer1.0-plugins-bad
Recommends: mesa-vulkan-drivers
Description: Native chat app for Twitch
 A chat app for viewers, moderators and streamers, with tabs, split views, emotes,
 saved logs and tools for moderating. Twitch's own player can be open beside it.
END
dpkg-deb --root-owner-group --build "$root" "$package" >/dev/null
