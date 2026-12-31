# Cuánto gasta de más Claude Desktop mientras SwapSkreen lo sigue. Alterna con y sin seguimiento
# para separar el efecto de lo que ya esté haciendo. Claude debe estar delante.
param([int] $Rounds = 3, [int] $Seconds = 10)
Add-Type 'using System;using System.Runtime.InteropServices;public class F{[DllImport("user32.dll")]public static extern IntPtr GetForegroundWindow();}'
$dir = Join-Path ([IO.Path]::GetTempPath()) "swapcost-$PID"; New-Item -ItemType Directory -Force $dir | Out-Null
$i = 13; $hot = 'force_game', 'toggle_automation', 'next_ready', 'mark_read', 'postpone_return', 'return_no_pause' | ForEach-Object { "$_ = `"Ctrl+Alt+Shift+F$i`""; $i++ }
"[general]`nlauncher_on_start = false`n[hotkeys]`n$($hot -join "`n")`n[[desktop_agents]]`nid = `"claude-chat`"`nname = `"Claude Chat`"`nexe = `"claude.exe`"`nenabled = true" | Set-Content "$dir\config.toml"
$env:SWAPSKREEN_HOME = $dir
function Claude { $p = Get-Process claude -ErrorAction SilentlyContinue; [pscustomobject]@{ Cpu = ($p | Measure-Object { $_.TotalProcessorTime.TotalMilliseconds } -Sum).Sum; Ram = ($p | Measure-Object PrivateMemorySize64 -Sum).Sum / 1MB } }
$sum = @{ sin = @(); con = @() }; $own = @(); $seen = 0
for ($r = 0; $r -lt $Rounds; $r++) {
    foreach ($mode in 'sin', 'con') {
        $app = if ($mode -eq 'con') { Start-Process "$PSScriptRoot\..\target\release\swapskreenw.exe" -PassThru }
        Start-Sleep 2
        $front = Get-Process -Id 0 -ErrorAction SilentlyContinue; $h = [F]::GetForegroundWindow()
        if ((Get-Process claude | Where-Object MainWindowHandle -EQ $h)) { $seen++ }
        $a = Claude; if ($app) { $app.Refresh(); $o = $app.TotalProcessorTime.TotalMilliseconds }
        $t = [Diagnostics.Stopwatch]::StartNew(); Start-Sleep $Seconds; $b = Claude; $ms = $t.Elapsed.TotalMilliseconds
        $sum[$mode] += ($b.Cpu - $a.Cpu) / $ms * 100
        if ($app) { $app.Refresh(); $own += ($app.TotalProcessorTime.TotalMilliseconds - $o) / $ms * 100; Stop-Process -Id $app.Id; Start-Sleep -Milliseconds 300 }
        "{0}: Claude {1:N1} % de un núcleo, {2:N0} MB privados" -f $mode, $sum[$mode][-1], $b.Ram
    }
}
$avg = { param($v) ($v | Measure-Object -Average).Average }
"MEDIA sin {0:N1} %, con {1:N1} %, diferencia {2:N1} puntos de un núcleo; SwapSkreen {3:N1} %; Claude delante en {4} de {5}" -f (& $avg $sum.sin), (& $avg $sum.con), ((& $avg $sum.con) - (& $avg $sum.sin)), (& $avg $own), $seen, ($Rounds * 2)
Remove-Item $dir -Recurse -Force -ErrorAction SilentlyContinue
