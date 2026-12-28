# Builds the installer and the portable archive into target\installer. CI and releases run the same script.
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
Set-Location (Join-Path $PSScriptRoot '..')

$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
$compiler = "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe", "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe" |
    Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $compiler) { throw 'Inno Setup 6 is missing: winget install JRSoftware.InnoSetup' }

cargo build --release --locked
Remove-Item target\installer -Recurse -Force -ErrorAction SilentlyContinue
& $compiler /Q "/DVersion=$version" packaging\flitbar.iss
Compress-Archive target\release\flitbar.exe, LICENSE, README.md "target\installer\flitbar-$version-portable.zip"

Get-ChildItem target\installer -File | ForEach-Object {
    $hash = (Get-FileHash $_ -Algorithm SHA256).Hash.ToLower()
    [IO.File]::WriteAllText("$($_.FullName).sha256", "$hash  $($_.Name)`n")
    "$hash  $($_.Name)"
}
