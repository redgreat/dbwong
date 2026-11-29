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
$bootstrap = Join-Path $out 'MicrosoftEdgeWebview2Setup.exe'
Invoke-WebRequest 'https://go.microsoft.com/fwlink/p/?LinkId=2124703' -OutFile $bootstrap
$signature = Get-AuthenticodeSignature -FilePath $bootstrap
if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Subject -notmatch 'CN=Microsoft Corporation(?:,|$)') {
    throw 'WebView2 installer signature validation failed'
}
$license = Join-Path $PSScriptRoot 'license.rtf'
candle.exe -nologo -arch x64 "-dVersion=$Version" "-dClientExe=$exe" "-dWebViewBootstrap=$bootstrap" "-dLicenseRtf=$license" -out $object (Join-Path $PSScriptRoot 'client.wxs')
if ($LASTEXITCODE) { throw 'MSI compilation failed' }
light.exe -nologo -ext WixUIExtension -ext WixUtilExtension -out $installer $object
if ($LASTEXITCODE) { throw 'MSI linking failed' }
