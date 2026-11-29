param([Parameter(Mandatory)][string]$Version)
$ErrorActionPreference = 'Stop'
if ($Version -notmatch '^\d+\.\d+\.\d+$') { throw 'Expected MSI version X.Y.Z' }
$desktop = Split-Path -Parent $PSScriptRoot
$manifest = Join-Path $desktop 'Cargo.toml'
$package = Get-Content -LiteralPath $manifest | Select-String '^version = "(.*)"$'
if ($package.Matches[0].Groups[1].Value -ne $Version) { throw 'Tag and Cargo package version differ' }
cargo test --locked --manifest-path $manifest
if ($LASTEXITCODE) { throw 'Desktop tests failed' }
cargo build --release --locked --manifest-path $manifest
if ($LASTEXITCODE) { throw 'Desktop build failed' }
$exe = Join-Path $desktop 'target/release/dbwong-client.exe'
$out = Join-Path $desktop 'dist'
New-Item -ItemType Directory -Force $out | Out-Null
$object = Join-Path $out 'client.wixobj'
$installer = Join-Path $out 'dbwong-client-windows-x64.msi'
candle.exe -nologo -arch x64 "-dVersion=$Version" "-dClientExe=$exe" -out $object (Join-Path $PSScriptRoot 'client.wxs')
if ($LASTEXITCODE) { throw 'MSI compilation failed' }
light.exe -nologo -out $installer $object
if ($LASTEXITCODE) { throw 'MSI linking failed' }
