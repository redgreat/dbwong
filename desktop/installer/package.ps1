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
$agreement = Join-Path $desktop 'assets/agreement.zh.txt'
$license = Join-Path $out 'agreement.zh.rtf'
$rtf = [System.Text.StringBuilder]::new('{\rtf1\ansi\ansicpg936\deff0{\fonttbl{\f0\fnil\fcharset134 Microsoft YaHei;}}\uc1\f0\fs20 ')
$unicodeUnits = 0
foreach ($line in (Get-Content -LiteralPath $agreement -Encoding utf8)) {
    foreach ($char in $line.ToCharArray()) {
        $value = [int]$char
        if ($value -gt 127) {
            $unicodeUnits++
            if ($value -gt 32767) { $value -= 65536 }
            [void]$rtf.Append('\u').Append($value).Append('?')
        } else {
            if ($char -in @('\','{','}')) { [void]$rtf.Append('\') }
            [void]$rtf.Append($char)
        }
    }
    [void]$rtf.AppendLine('\par')
}
[void]$rtf.Append('}')
$licenseRtf = $rtf.ToString()
if ([regex]::Matches($licenseRtf, '\\u-?\d+\?').Count -ne $unicodeUnits) {
    throw 'Chinese agreement contains invalid RTF Unicode escapes'
}
[System.IO.File]::WriteAllText($license,$licenseRtf,[System.Text.Encoding]::ASCII)
$icon = Join-Path $desktop 'assets/database.ico'
$mit = Join-Path (Split-Path -Parent $desktop) 'LICENSE'
candle.exe -nologo -arch x64 "-dVersion=$Version" "-dAppIcon=$icon" "-dMitLicense=$mit" "-dClientExe=$exe" "-dWebViewBootstrap=$bootstrap" "-dLicenseRtf=$license" -out $object (Join-Path $PSScriptRoot 'client.wxs')
if ($LASTEXITCODE) { throw 'MSI compilation failed' }
light.exe -nologo -ext WixUIExtension -ext WixUtilExtension -cultures:zh-cn -out $installer $object
if ($LASTEXITCODE) { throw 'MSI linking failed' }
