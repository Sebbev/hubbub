# Builds target\HubbubSetup-<version>.exe, which installs Hubbub for one user.
# Needs Inno Setup: winget install JRSoftware.InnoSetup
# The installer isn't signed, so Windows warns about it on other computers.
# Also cargo-about, for the list of licenses:
#   cargo install --locked --features cli cargo-about
$ErrorActionPreference = 'Stop'
Set-Location "$PSScriptRoot\.."

$places = "$env:LOCALAPPDATA\Programs", $env:ProgramFiles, ${env:ProgramFiles(x86)}
$compiler = Get-ChildItem ($places | ForEach-Object { "$_\Inno Setup *\ISCC.exe" }) -ErrorAction Ignore |
    Select-Object -Last 1
if (-not $compiler) { throw 'Inno Setup is missing. Run: winget install JRSoftware.InnoSetup' }

New-Item -ItemType Directory -Force target | Out-Null
# Fails if a library has a license that about.toml doesn't accept.
cargo about generate --locked --fail --workspace about.hbs -o target\LICENSES-OTHERS.txt
if ($LASTEXITCODE) {
    throw 'The list of licenses could not be made. Is cargo-about there? See the top of this script.'
}
cargo run -p chat_core --example licenses -- target\LICENSES-OTHERS.txt
if ($LASTEXITCODE) { throw 'The list of licenses could not be completed' }

# Messages about crashes name source files, and with them the folders, and so the
# name, of whoever builds. The last one that fits is used. These flags replace the
# ones in .cargo/config.toml, so its flag for the C++ runtime is here too.
$registry = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { "$HOME\.cargo" }
$folders = @{ Path = $HOME; Name = 'home' }, @{ Path = $registry; Name = 'cargo' }, @{ Path = "$PWD"; Name = 'hubbub' }
# Cargo's folder can be a link to another drive, and both paths turn up.
$real = (Get-Item "$registry\registry" -Force).Target
if ($real) { $folders += @{ Path = "$real"; Name = 'cargo\registry' } }
$flags = @('-C', 'target-feature=+crt-static') +
    ($folders | ForEach-Object { "--remap-path-prefix=$($_.Path)=$($_.Name)" })
$env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]0x1f
try { cargo build --release -p app -p player }
finally { Remove-Item Env:CARGO_ENCODED_RUSTFLAGS }
if ($LASTEXITCODE) { throw 'The build failed' }

$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
foreach ($program in 'hubbub', 'player') {
    $bytes = [IO.File]::ReadAllBytes("$PWD\target\release\$program.exe")
    if ([Text.Encoding]::GetEncoding(28591).GetString($bytes).Contains("$HOME\")) {
        throw "$program.exe contains the path of your own folder"
    }
}
& $compiler.FullName /Qp "/DVersion=$version" scripts\hubbub.iss
if ($LASTEXITCODE) { throw 'The installer could not be made' }
Write-Host "Built target\HubbubSetup-$version.exe"
