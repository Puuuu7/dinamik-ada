# Dinamik Ada (Rust) derleme betigi: dist\DinamikAda-Setup.exe uretir.
# Gerekenler: Rust (rustup, stable-msvc) ve Visual Studio C++ derleme araclari.
$ErrorActionPreference = "Stop"
$root = $PSScriptRoot
$cargo = Join-Path $env:USERPROFILE ".cargo\bin\cargo.exe"
if (-not (Test-Path $cargo)) { $cargo = "cargo" }
# uzun klasor yollarinda derleme sorun cikarmasin diye cikti kisa bir yola
$env:CARGO_TARGET_DIR = Join-Path $env:TEMP "ada-target"
Push-Location (Join-Path $root "rust")
try { & $cargo build --release; if ($LASTEXITCODE -ne 0) { throw "derleme basarisiz" } }
finally { Pop-Location }
New-Item -ItemType Directory -Force (Join-Path $root "dist") | Out-Null
$out = Join-Path $root "dist\DinamikAda-Setup.exe"
Copy-Item (Join-Path $env:CARGO_TARGET_DIR "release\DinamikAda.exe") $out -Force
"Hazir: dist\DinamikAda-Setup.exe ({0:N2} MB)" -f ((Get-Item $out).Length / 1MB)