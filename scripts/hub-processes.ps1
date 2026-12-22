param(
    [switch]$Stop,
    [string]$OutFile
)

# Проверяет (и при -Stop закрывает) ВСЕ процессы AgenaHub:
# и GUI, и MCP-адаптеры `agena-hub.exe --mcp`, которые запускают агенты.
# Перед обновлением/пересборкой exe нужно закрыть оба типа, иначе файл занят.
$procs = @(
    Get-CimInstance Win32_Process -Filter "Name = 'agena-hub.exe'" |
        Sort-Object ProcessId
)

$lines = foreach ($p in $procs) {
    $kind = if ($p.CommandLine -match '--mcp') { 'MCP' } else { 'GUI' }
    "PID $($p.ProcessId) [$kind]: $($p.CommandLine)"
}

if ($Stop) {
    foreach ($p in $procs) {
        Stop-Process -Id $p.ProcessId -Force -ErrorAction SilentlyContinue
    }
}

$text = if (@($lines).Count -gt 0) { @($lines) -join "`r`n" } else { '' }
if ($OutFile) {
    # BOM нужен, чтобы Inno Setup (Unicode) прочитал файл как UTF-8.
    [System.IO.File]::WriteAllText($OutFile, $text, [System.Text.UTF8Encoding]::new($true))
}

if (@($lines).Count -gt 0) {
    @($lines) | Write-Output
} else {
    Write-Output 'Процессы AgenaHub не найдены.'
}
