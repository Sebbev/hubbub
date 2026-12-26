# Builds the installer and signs it, so that Hubbub accepts it as an update.
# Needs Minisign: winget install jedisct1.minisign
#
# The key is made once, with: minisign -G -f -p crates\core\release.pub
# Keep a copy of the secret half and its password somewhere safe. Without them no
# copy that is already out there can be updated.
$ErrorActionPreference = 'Stop'
Set-Location "$PSScriptRoot\.."

if (-not (Get-Command minisign -ErrorAction Ignore)) {
    throw 'Minisign is missing. Run: winget install jedisct1.minisign'
}
$key = 'crates\core\release.pub'
if ((Get-Content $key).Count -lt 2) { throw "There is no key yet. Run: minisign -G -f -p $key" }

& "$PSScriptRoot\bundle-windows.ps1"
$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
$installer = "target\HubbubSetup-$version.exe"
# Hubbub looks for this name and this text. See crates/core/src/update.rs.
minisign -S -m $installer -x "$installer.minisig" -t "hubbub $version"
if ($LASTEXITCODE) { throw 'The installer could not be signed' }
minisign -V -m $installer -x "$installer.minisig" -p $key
if ($LASTEXITCODE) { throw "The signature doesn't fit $key" }

# The same file under a name that never changes, so the website can always link to
# the newest: releases/latest/download/HubbubSetup.exe
Copy-Item $installer target\HubbubSetup.exe

Write-Host "Put these files in a GitHub release with the tag v${version}:"
Write-Host "  $installer"
Write-Host "  $installer.minisig"
Write-Host "  target\HubbubSetup.exe"
