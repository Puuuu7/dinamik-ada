# Dinamik Ada kurulum dosyasini uretir: dist\DinamikAda-Setup.exe
# Gerekenler: .NET 9 SDK (https://dotnet.microsoft.com/download). Ilk derlemede NuGet'ten paketler iner.
# Kaynak, uzun klasor yollarinin WPF derlemesini bozmamasi icin once kisa bir gecici klasore kopyalanir.
$ErrorActionPreference = 'Stop'
$root = $PSScriptRoot
$work = Join-Path $env:TEMP 'DinamikAda-build'
$dist = Join-Path $root 'dist'

if (Test-Path $work) { Remove-Item $work -Recurse -Force }
New-Item -ItemType Directory -Force -Path "$work\src" | Out-Null
robocopy (Join-Path $root 'src') "$work\src" /E /XD bin obj /NFL /NDL /NJH /NJS | Out-Null

dotnet publish "$work\src\DinamikAda.csproj" -c Release -o "$work\out" -nologo
if ($LASTEXITCODE -ne 0) { throw "Derleme basarisiz." }

New-Item -ItemType Directory -Force -Path $dist | Out-Null
Copy-Item "$work\out\DinamikAda.exe" (Join-Path $dist 'DinamikAda-Setup.exe') -Force
Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue
$size = [math]::Round((Get-Item (Join-Path $dist 'DinamikAda-Setup.exe')).Length / 1MB, 1)
Write-Host "Hazir: dist\DinamikAda-Setup.exe ($size MB)"
