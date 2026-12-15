$ErrorActionPreference = 'Stop'
$target = $env:TELIO_INSTALL_TARGET
$source = $env:TELIO_INSTALL_SOURCE
$digest = $env:TELIO_INSTALL_DIGEST
$stage = "$target.update-$PID"
$backup = "$target.previous"
try {
    Wait-Process -Id ([int]$env:TELIO_INSTALL_PID) -Timeout 20 -ErrorAction SilentlyContinue
    if ((Get-FileHash -LiteralPath $source -Algorithm SHA256).Hash -ne $digest) { throw 'Paket doğrulanamadı.' }
    [System.IO.File]::Copy($source, $stage, $false)
    if ((Get-FileHash -LiteralPath $stage -Algorithm SHA256).Hash -ne $digest) { throw 'Kopya doğrulanamadı.' }
    [System.IO.File]::Replace($stage, $target, $backup, $true)
} catch {
    try { [System.IO.File]::WriteAllText((Join-Path $env:LOCALAPPDATA 'Telio/update-error.txt'), $_.Exception.Message) } catch { }
} finally {
    if (Test-Path -LiteralPath $stage) { Remove-Item -LiteralPath $stage -Force }
    if (Test-Path -LiteralPath $target) { Start-Process -FilePath $target -WindowStyle Hidden }
}
