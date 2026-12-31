# Genera `dist` desde cero: cuatro programas, la guía y sus sumas. Descarga dependencias la primera vez.
#   .\tools\build.ps1          compila y empaqueta
#   .\tools\build.ps1 -Zip     además, el .zip de la versión y sus sumas, en target\release-files
param([switch] $Zip)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$cargo = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { "$HOME\.cargo" }
$rustup = if ($env:RUSTUP_HOME) { $env:RUSTUP_HOME } else { "$HOME\.rustup" }
$env:PATH = "$cargo\bin;$env:PATH"
function Assert-Ok($what) { if ($LASTEXITCODE) { throw "Falló: $what" } }

# Rust incrusta en el programa la ruta de cada archivo compilado, con el nombre del usuario.
# `/Brepro` quita la fecha: el mismo código produce los mismos bytes, salvo en el panel (Tauri).
$flags = "--remap-path-prefix=$root=swapskreen", "--remap-path-prefix=$cargo=cargo", "--remap-path-prefix=$rustup=rustup",
    '-Clink-arg=/Brepro', '-Clink-arg=/PDBALTPATH:%_PDB%'
$before = $env:CARGO_ENCODED_RUSTFLAGS, $env:CARGO_TARGET_DIR
try {
    $env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]0x1f
    Push-Location "$root\apps\settings"
    try {
        npm ci --no-fund --no-audit --silent; Assert-Ok 'npm ci'
        npx tsc; Assert-Ok 'tsc'
        $env:CARGO_TARGET_DIR = "$root\target\dist-panel"
        Push-Location src-tauri
        try { cargo build --release --locked; Assert-Ok 'panel' } finally { Pop-Location }
    } finally { Pop-Location }
    $env:CARGO_TARGET_DIR = "$root\target\dist-core"
    Push-Location $root
    try { cargo build --release --locked -p swapskreen -p swap-hook; Assert-Ok 'núcleo' } finally { Pop-Location }
} finally { $env:CARGO_ENCODED_RUSTFLAGS, $env:CARGO_TARGET_DIR = $before }

$out = "$root\dist"
if (Test-Path $out) {
    # Solo lo que genera este script; si hay algo más, no es suyo.
    $mine = 'swapskreen.exe', 'swapskreenw.exe', 'swap-hook.exe', 'swapskreen-settings.exe', 'LEEME.md', 'LICENSE', 'THIRD-PARTY-NOTICES.txt', 'SHA256SUMS.txt'
    Get-ChildItem $out | Where-Object Name -In $mine | Remove-Item -Force
    $rest = Get-ChildItem $out; if ($rest) { throw "dist contiene archivos ajenos: $($rest.Name -join ', ')" }
}
New-Item -ItemType Directory -Force $out | Out-Null
Copy-Item "$root\target\dist-core\release\swapskreen.exe", "$root\target\dist-core\release\swapskreenw.exe",
    "$root\target\dist-core\release\swap-hook.exe", "$root\target\dist-panel\release\swapskreen-settings.exe" $out
Copy-Item "$root\docs\guia.md" "$out\LEEME.md"
Copy-Item "$root\LICENSE" $out
# Se detiene si a algún componente incluido le falta su licencia.
node "$root\tools\notices.mjs" "$out\THIRD-PARTY-NOTICES.txt"; Assert-Ok 'avisos de terceros'

# Nada del paquete puede llevar dentro rutas o el nombre de quien lo compiló.
$bad = foreach ($f in Get-ChildItem $out -File) {
    $b = [IO.File]::ReadAllBytes($f)
    $text = [Text.Encoding]::Latin1.GetString($b) + [Text.Encoding]::Unicode.GetString($b) + [Text.Encoding]::Unicode.GetString($b, 1, $b.Length - 1)
    foreach ($p in $HOME, $HOME.Replace('\', '/'), $root, "\$env:USERNAME\", "/$env:USERNAME/") {
        if ($text.IndexOf($p, [StringComparison]::OrdinalIgnoreCase) -ge 0) { "$($f.Name): contiene una ruta personal" }
    }
}
if ($bad) { $bad | Select-Object -Unique | Write-Host; throw 'Paquete descartado: contiene rutas personales' }

Get-ChildItem $out -File | Get-FileHash -Algorithm SHA256 | ForEach-Object { "$($_.Hash.ToLower())  $(Split-Path $_.Path -Leaf)" } | Set-Content "$out\SHA256SUMS.txt"
if ($Zip) {
    $version = [regex]::Match((Get-Content "$root\Cargo.toml" -Raw), '(?m)^version = "([^"]+)"').Groups[1].Value
    $files = "$root\target\release-files"; New-Item -ItemType Directory -Force "$files\SwapSkreen" | Out-Null
    Get-ChildItem "$files\SwapSkreen" | Remove-Item -Force
    Copy-Item "$out\*" "$files\SwapSkreen"
    $name = "SwapSkreen-v$version-win64.zip"
    Compress-Archive "$files\SwapSkreen" "$files\$name" -Force
    # Las del paquete y, además, la del propio .zip.
    @("$((Get-FileHash "$files\$name").Hash.ToLower())  $name") + (Get-Content "$out\SHA256SUMS.txt") | Set-Content "$files\SHA256SUMS.txt"
}
Get-ChildItem $out | Select-Object Name, @{ n = 'MB'; e = { [math]::Round($_.Length / 1MB, 1) } }
