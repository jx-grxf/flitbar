# Installs the Inno Setup version Flitbar is built with. Used by CI, where winget is not available.
$ErrorActionPreference = 'Stop'

$url = 'https://github.com/jrsoftware/issrc/releases/download/is-6_7_3/innosetup-6.7.3.exe'
$sha256 = '9c73c3bae7ed48d44112a0f48e66742c00090bdb5bef71d9d3c056c66e97b732'

$setup = Join-Path ([IO.Path]::GetTempPath()) 'innosetup.exe'
Invoke-WebRequest $url -OutFile $setup
if ((Get-FileHash $setup -Algorithm SHA256).Hash -ne $sha256) { throw 'The Inno Setup download does not match its SHA-256' }

$process = Start-Process $setup -ArgumentList '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', '/CURRENTUSER' -Wait -PassThru
if ($process.ExitCode) { throw "Inno Setup exited with $($process.ExitCode)" }
