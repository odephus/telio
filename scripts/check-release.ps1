$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding($false)
$env:GIT_TERMINAL_PROMPT = '0'
$env:GCM_INTERACTIVE = 'never'
$repo = 'odephus/telio'
$headers = @{ Accept = 'application/vnd.github+json'; 'User-Agent' = 'Telio-Updater'; 'X-GitHub-Api-Version' = '2022-11-28' }

function Name-Version([string]$tag) {
    if ($tag -notmatch '^v?(\d{1,6}\.\d{1,6}\.\d{1,6})(?:-(?:preview|rc)\.(\d{1,6}))?$') { return $null }
    $base = [version]$Matches[1]
    $rank = if ($Matches[2]) { [int]$Matches[2] } else { [int]::MaxValue }
    return [version]::new($base.Major, $base.Minor, $base.Build, $rank)
}

try {
    $current = Name-Version $env:TELIO_CURRENT_VERSION
    if (-not $current) { throw 'Uygulamanın sürümü okunamadı.' }
    $url = "https://api.github.com/repos/$repo/releases?per_page=30"
    try { $releases = Invoke-RestMethod -Uri $url -Headers $headers -TimeoutSec 15 }
    catch {
        if ([int]$_.Exception.Response.StatusCode -notin 401, 404 -or -not (Get-Command git.exe -ErrorAction SilentlyContinue)) { throw }
        $credential = @('protocol=https', 'host=github.com', '') -join "`n"
        $secret = ($credential + "`n") | git.exe credential fill 2>$null | Where-Object { $_.StartsWith('password=') } | Select-Object -First 1
        if (-not $secret) { throw 'Özel Telio deposunu okumak için bu bilgisayarda GitHub oturumu gerekiyor.' }
        $headers.Authorization = 'Bearer ' + $secret.Substring(9)
        $releases = Invoke-RestMethod -Uri $url -Headers $headers -TimeoutSec 15
        $secret = $null
    }
    $release = $null
    $asset = $null
    $newest = $current
    foreach ($item in $releases) {
        if ($item.draft -or (($item.prerelease -or $item.tag_name.Contains('-')) -and $env:TELIO_UPDATE_CHANNEL -ne 'rolling')) { continue }
        $version = Name-Version $item.tag_name
        $payload = $item.assets | Where-Object { $_.name -eq 'Telio-Windows-x64.exe' -and $_.digest -match '^sha256:[0-9a-f]{64}$' -and $_.size -lt 15000000 } | Select-Object -First 1
        if ($version -and $version -gt $newest -and $payload) { $release = $item; $asset = $payload; $newest = $version }
    }
    if (-not $release) { [Console]::WriteLine('CURRENT'); exit 0 }
    $tag = $release.tag_name
    $digest = $asset.digest.Substring(7).ToLowerInvariant()
    $directory = Join-Path $env:LOCALAPPDATA 'Telio/updates'
    New-Item -ItemType Directory -Path $directory -Force | Out-Null
    $destination = Join-Path $directory "$tag.exe"
    if (-not (Test-Path -LiteralPath $destination) -or (Get-FileHash -LiteralPath $destination -Algorithm SHA256).Hash.ToLowerInvariant() -ne $digest) {
        $temporary = Join-Path $directory "$tag.$PID.tmp"
        try {
            $headers.Accept = 'application/octet-stream'
            if ($asset.id -notmatch '^\d+$') { throw 'Sürüm dosyası kimliği geçersiz.' }
            Invoke-WebRequest -UseBasicParsing -Uri "https://api.github.com/repos/$repo/releases/assets/$($asset.id)" -Headers $headers -TimeoutSec 30 -OutFile $temporary
            $hash = (Get-FileHash -LiteralPath $temporary -Algorithm SHA256).Hash.ToLowerInvariant()
            if ($hash -ne $digest) { throw 'Güncelleme dosyasının SHA-256 doğrulaması başarısız.' }
            Move-Item -LiteralPath $temporary -Destination $destination -Force
        } finally {
            if (Test-Path -LiteralPath $temporary) { Remove-Item -LiteralPath $temporary -Force }
        }
    }
    [Console]::WriteLine("READY|$tag|$digest")
} catch {
    [Console]::Error.WriteLine($_.Exception.Message)
    exit 1
}
