# Buduje Tune Cache i sklada gotowy program w katalogu dist\
$ErrorActionPreference = "Stop"
Set-Location $PSScriptRoot

New-Item -ItemType Directory -Force -Path dist | Out-Null

cargo build --release
if ($LASTEXITCODE -ne 0) { throw "cargo build nie powiodl sie (kod $LASTEXITCODE). Blad jest powyzej." }

Copy-Item target\release\tunecache.exe dist\ -Force
Copy-Item LICENSE, README.md, README.pl.md, THIRD-PARTY.md dist\ -Force

Write-Host ""
Write-Host "Gotowe. Uruchom dist\tunecache.exe (sledzenie odczytow wymaga administratora)."
