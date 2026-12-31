# Compila todo y deja lo necesario para usar SwapSkreen en `dist`.
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$env:PATH = "$HOME\.cargo\bin;$env:PATH"
function Invoke-Step($what) { if ($LASTEXITCODE) { throw "Falló: $what" } }

Push-Location "$root\apps\settings"
try {
    if (-not (Test-Path node_modules)) { npm ci --no-fund --no-audit; Invoke-Step 'npm ci' }
    npx tsc; Invoke-Step 'tsc'
    Push-Location src-tauri
    try { cargo build --release; Invoke-Step 'panel' } finally { Pop-Location }
} finally { Pop-Location }
Push-Location $root
try { cargo build --release -p swapskreen -p swap-hook; Invoke-Step 'núcleo' } finally { Pop-Location }

New-Item -ItemType Directory -Force "$root\dist" | Out-Null
Copy-Item "$root\target\release\swapskreen.exe", "$root\target\release\swapskreenw.exe", "$root\target\release\swap-hook.exe",
    "$root\apps\settings\src-tauri\target\release\swapskreen-settings.exe" "$root\dist" -Force
Get-ChildItem "$root\dist\*.exe" | Select-Object Name, @{ n = 'MB'; e = { [math]::Round($_.Length / 1MB, 1) } }
