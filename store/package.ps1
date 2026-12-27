# Builds the two files of a release in target\release-files:
#   Cornershot-<version>-x64.msix   for the Microsoft Store, which signs it
#   Cornershot-<version>-x64.zip    for GitHub, with the program and the licenses
# The version comes from Cargo.toml.
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$root = Split-Path $PSScriptRoot
Set-Location $root

$version = [regex]::Match((Get-Content Cargo.toml -Raw), '(?m)^version = "(.+?)"').Groups[1].Value
# Not the usual target folder: the program there can be in use.
cargo build --release --locked --target-dir target/package
$exe = "$root\target\package\release\cornershot.exe"

$out = "$root\target\release-files"
$stage = "$root\target\package\stage"
Remove-Item $out, $stage -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory $out, "$stage\zip", "$stage\msix\images" | Out-Null

# GitHub
Copy-Item $exe, LICENSE "$stage\zip"
Copy-Item THIRD-PARTY.md "$stage\zip\THIRD-PARTY.md"
Compress-Archive "$stage\zip\*" "$out\Cornershot-$version-x64.zip"

# Microsoft Store
$kit = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\10.*\x64\makeappx.exe" |
    Sort-Object FullName | Select-Object -Last 1 -ExpandProperty DirectoryName
Copy-Item $exe, LICENSE, THIRD-PARTY.md "$stage\msix"
Copy-Item "$PSScriptRoot\images\*" "$stage\msix\images" -Exclude 'listing-*'
# The Store keeps the fourth number for itself.
(Get-Content "$PSScriptRoot\AppxManifest.xml" -Raw).Replace('Version="0.0.0.0"', "Version=`"$version.0`"") |
    Set-Content "$stage\msix\AppxManifest.xml"
# The list of the pictures for each scale.
& "$kit\makepri.exe" createconfig /cf "$stage\pri.xml" /dq en-US /pv 10.0.0 /o | Out-Null
$pri = Get-Content "$stage\pri.xml" -Raw
# Keep all sizes in one package, not in a separate package for each scale.
$pri -replace '(?s)<packaging>.*?</packaging>', '' | Set-Content "$stage\pri.xml"
& "$kit\makepri.exe" new /pr "$stage\msix" /cf "$stage\pri.xml" /mn "$stage\msix\AppxManifest.xml" /of "$stage\msix\resources.pri" /o | Out-Null
& "$kit\makeappx.exe" pack /d "$stage\msix" /p "$out\Cornershot-$version-x64.msix" /o | Out-Null

Get-ChildItem $out | Select-Object Name, @{ n = 'MB'; e = { [math]::Round($_.Length / 1MB, 1) } },
    @{ n = 'SHA256'; e = { (Get-FileHash $_).Hash } } | Format-List
