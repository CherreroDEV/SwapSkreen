# Memoria y CPU del proceso residente con configuración aislada: tools\idle-test.ps1 [-Agent busy|ask|done|none] [-Seconds 40] [-Collapsed]
# Muestra un segundo HUD mientras dura; no toma el foco ni el teclado.
param([ValidateSet('none', 'busy', 'ask', 'done')] $Agent = 'none', [int] $Seconds = 40, [switch] $Collapsed, $Exe = "$PSScriptRoot\..\target\release\swapskreenw.exe")
$dir = Join-Path ([IO.Path]::GetTempPath()) "swapidle-$PID-$Agent"
New-Item -ItemType Directory -Force $dir | Out-Null
$keys = 'force_game', 'toggle_automation', 'next_ready', 'mark_read', 'postpone_return', 'return_no_pause'
$i = 13; $hot = $keys | ForEach-Object { "$_ = `"Ctrl+Alt+Shift+F$i`""; $i++ }
"[general]`nlauncher_on_start = false`n[hud]`ncollapsed = $("$Collapsed".ToLower())`n[hotkeys]`n$($hot -join "`n")" | Set-Content "$dir\config.toml"
$env:SWAPSKREEN_HOME = $dir
$p = Start-Process $Exe -PassThru
try {
    Start-Sleep 2
    $rt = Get-Content "$dir\runtime.json" | ConvertFrom-Json
    $kinds = @{ none = @(); busy = @('prompt_submitted'); ask = @('prompt_submitted', 'permission_requested'); done = @('prompt_submitted', 'turn_completed') }[$Agent]
    foreach ($k in $kinds) {
        $now = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
        $body = @{ v = 1; event_id = "$k"; source = 'claude-code'; session_id = 's'; kind = $k; sent_at_ms = $now; request_fingerprint = 'r'; cwd_name = 'prueba' } | ConvertTo-Json
        Invoke-RestMethod "http://127.0.0.1:$($rt.port)/v1/events" -Method Post -Headers @{ Authorization = "Bearer $($rt.token)" } -Body $body | Out-Null
        Start-Sleep -Milliseconds 100
    }
    Start-Sleep 2; $p.Refresh(); $c = $p.TotalProcessorTime.TotalMilliseconds; $t = [Diagnostics.Stopwatch]::StartNew()
    Start-Sleep $Seconds; $p.Refresh()
    $used = $p.TotalProcessorTime.TotalMilliseconds - $c; $core = $used / $t.Elapsed.TotalMilliseconds * 100
    '{0,-5} plegado={1}: CPU {2:N2} % de un núcleo, {3:N3} % del equipo; {4:N1} MB, {5:N1} privados' -f $Agent, $Collapsed, $core, ($core / [Environment]::ProcessorCount), ($p.WorkingSet64 / 1MB), ($p.PrivateMemorySize64 / 1MB)
} finally { Stop-Process -Id $p.Id -ErrorAction SilentlyContinue; Start-Sleep -Milliseconds 300; Remove-Item $dir -Recurse -Force -ErrorAction SilentlyContinue }
