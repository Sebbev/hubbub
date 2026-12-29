#!/bin/bash
# Builds a package for the kind of Linux it runs on:
#   Fedora: target/hubbub-<version>-1.x86_64.rpm
#   Ubuntu: target/hubbub_<version>_amd64.deb
# With "flatpak" after its name, one for any Linux that has Flatpak:
#   target/hubbub-<version>-x86_64.flatpak
# It works on the version it was built on and newer ones, so build it on the oldest
# that should have it, for example in a container. A Flatpak brings its own libraries,
# so where that is built makes no difference.
# Needs what BUILD-LINUX.md lists, and on Fedora: sudo dnf install rpm-build
# Also cargo-about, for the list of licenses:
#   cargo install --locked --features cli cargo-about
# And for a Flatpak:
#   flatpak install flathub org.gnome.Sdk//50 org.gnome.Platform//50
set -euo pipefail
cd "$(dirname "$0")/.."
repo=$PWD
kind=${1:-}
mkdir -p target
# Fails if a library has a license that about.toml doesn't accept.
cargo about generate --locked --fail --workspace --target x86_64-unknown-linux-gnu \
  about.hbs -o target/LICENSES-OTHERS.txt
cargo run --locked -p chat_core --example licenses -- target/LICENSES-OTHERS.txt

# Messages about crashes name source files, and with them the folders, and so the
# name, of whoever builds. The last one that fits is used.
cargo_home=${CARGO_HOME:-$HOME/.cargo}
flags=()
for folder in "$HOME=home" "$cargo_home=cargo" "$repo=hubbub"; do
  flags+=("--remap-path-prefix=$folder")
  CFLAGS="${CFLAGS:-} -ffile-prefix-map=$folder"
done
export CFLAGS
CARGO_ENCODED_RUSTFLAGS=$(IFS=$'\x1f'; echo "${flags[*]}")
export CARGO_ENCODED_RUSTFLAGS
build=(cargo build --locked --release -p app -p player)
built=target/release
if [[ $kind == flatpak ]]; then
  # With the libraries it will run with, and in a folder of its own because of them.
  built=target/flatpak/build/release
  flatpak run --share=network --filesystem="$repo" --filesystem="$cargo_home" \
    --filesystem="${RUSTUP_HOME:-$HOME/.rustup}" --env=PATH="$cargo_home/bin:/usr/bin" \
    --env=CFLAGS="$CFLAGS" --env=CARGO_ENCODED_RUSTFLAGS="$CARGO_ENCODED_RUSTFLAGS" \
    --env=CARGO_TARGET_DIR="$repo/target/flatpak/build" --env=CARGO_HOME="$cargo_home" \
    ${RUSTUP_TOOLCHAIN:+--env=RUSTUP_TOOLCHAIN="$RUSTUP_TOOLCHAIN"} --cwd="$repo" \
    --command="${build[0]}" org.gnome.Sdk//50 "${build[@]:1}"
else
  "${build[@]}"
fi

private=(-e "$cargo_home/" -e "$repo/")
# In a container this names nobody, and "accessible/root/" is in the app itself.
if [[ $HOME != /root ]]; then private+=(-e "$HOME/"); fi
rm -rf target/rpm
mkdir -p target/rpm
for program in hubbub player; do
  # Leaves out the notes for debuggers. The names of functions stay, so reports about
  # crashes can still be read.
  strip -S -o "target/rpm/$program" "$built/$program"
  if grep -qF "${private[@]}" "target/rpm/$program"; then
    echo "$program contains the path of your own folder" >&2
    exit 1
  fi
done

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
if [[ $kind == flatpak ]]; then
  package=hubbub-$version-x86_64.flatpak
  scripts/flatpak.sh "$version" "target/$package"
elif command -v dpkg-deb >/dev/null; then
  package=hubbub_${version}_amd64.deb
  scripts/deb.sh "$version" "target/$package"
else
  package=hubbub-$version-1.x86_64.rpm
  # The package would otherwise name the computer it was built on.
  rpmbuild -bb --quiet --define "_topdir $repo/target/rpm" --define "_buildhost localhost" \
    --define "repo $repo" --define "version $version" scripts/hubbub.spec
  mv "target/rpm/RPMS/x86_64/$package" "target/$package"
fi
# The same file under a name that stays, for links to the newest version.
cp "target/$package" "target/hubbub.${package##*.}"
echo "Built target/$package"
