$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding($false)
$env:GIT_TERMINAL_PROMPT = '0'
$env:GCM_INTERACTIVE = 'never'
$repo = 'odephus/telio'
$headers = @{ Accept = 'application/vnd.github+json'; 'User-Agent' = 'Telio-Updater'; 'X-GitHub-Api-Version' = '2022-11-28' }

function Update-Text([string]$Turkish, [string]$English) {
    if ($env:TELIO_UI_LANGUAGE -eq 'en') { return $English }
    return $Turkish
}

function Name-Version([string]$tag) {
    if ($tag -notmatch '^v?(\d{1,6}\.\d{1,6}\.\d{1,6})(?:-(?:preview|rc)\.(\d{1,6}))?$') { return $null }
    $base = [version]$Matches[1]
    $rank = if ($Matches[2]) {
        [int]$Matches[2] + $(if ($tag -match '-rc\.') { 1000000 } else { 0 })
    } else { [int]::MaxValue }
    return [version]::new($base.Major, $base.Minor, $base.Build, $rank)
}

function Save-Asset($asset, [string]$destination) {
    $digest = $asset.digest.Substring(7).ToLowerInvariant()
    if (-not (Test-Path -LiteralPath $destination) -or (Get-FileHash -LiteralPath $destination -Algorithm SHA256).Hash.ToLowerInvariant() -ne $digest) {
        $temporary = "$destination.$PID.tmp"
        try {
            $assetHeaders = $headers.Clone()
            $assetHeaders.Accept = 'application/octet-stream'
            if ($asset.id -notmatch '^\d+$') { throw (Update-Text 'Sürüm dosyası kimliği geçersiz.' 'Invalid release asset ID.') }
            Invoke-WebRequest -UseBasicParsing -Uri "https://api.github.com/repos/$repo/releases/assets/$($asset.id)" -Headers $assetHeaders -TimeoutSec 30 -OutFile $temporary
            if ((Get-Item -LiteralPath $temporary).Length -ne $asset.size -or (Get-FileHash -LiteralPath $temporary -Algorithm SHA256).Hash.ToLowerInvariant() -ne $digest) {
                throw (Update-Text 'Güncelleme dosyasının boyutu veya SHA-256 değeri doğrulanamadı.' 'The update file size or SHA-256 digest could not be verified.')
            }
            Move-Item -LiteralPath $temporary -Destination $destination -Force
        } finally {
            if (Test-Path -LiteralPath $temporary) { Remove-Item -LiteralPath $temporary -Force }
        }
    }
    return $digest
}

try {
    $current = Name-Version $env:TELIO_CURRENT_VERSION
    if (-not $current) { throw (Update-Text 'Uygulamanın sürümü okunamadı.' 'Could not read the application version.') }
    $url = "https://api.github.com/repos/$repo/releases?per_page=30"
    try { $releases = Invoke-RestMethod -Uri $url -Headers $headers -TimeoutSec 15 }
    catch {
        if ([int]$_.Exception.Response.StatusCode -notin 401, 404 -or -not (Get-Command git.exe -ErrorAction SilentlyContinue)) { throw }
        $credential = @('protocol=https', 'host=github.com', '') -join "`n"
        $secret = ($credential + "`n") | git.exe credential fill 2>$null | Where-Object { $_.StartsWith('password=') } | Select-Object -First 1
        if (-not $secret) { throw (Update-Text 'Özel Telio deposunu okumak için bu bilgisayarda GitHub oturumu gerekiyor.' 'Sign in to GitHub on this computer to read the private Telio repository.') }
        $headers.Authorization = 'Bearer ' + $secret.Substring(9)
        $releases = Invoke-RestMethod -Uri $url -Headers $headers -TimeoutSec 15
        $secret = $null
    }
    $release = $null
    $asset = $null
    $newest = $current
    $androidRelease = $null
    $androidAsset = $null
    $newestAndroid = [version]::new(0, 0, 0, 0)
    foreach ($item in $releases) {
        if ($item.draft -or (($item.prerelease -or $item.tag_name.Contains('-')) -and $env:TELIO_UPDATE_CHANNEL -ne 'rolling')) { continue }
        $version = Name-Version $item.tag_name
        $payload = $item.assets | Where-Object { $_.name -eq 'Telio-Windows-x64.exe' -and $_.digest -match '^sha256:[0-9a-f]{64}$' -and $_.size -gt 0 -and $_.size -lt 15000000 } | Select-Object -First 1
        if ($version -and $version -gt $newest -and $payload) { $release = $item; $asset = $payload; $newest = $version }
        if ($env:TELIO_CHECK_ANDROID -eq '1' -and $version -and $version -gt $newestAndroid) {
            $apk = $item.assets | Where-Object { $_.name -eq 'Telio-Android.apk' -and $_.digest -match '^sha256:[0-9a-f]{64}$' -and $_.size -gt 0 -and $_.size -le 8MB } | Select-Object -First 1
            if ($apk) { $androidRelease = $item; $androidAsset = $apk; $newestAndroid = $version }
        }
    }
    $directory = Join-Path $env:LOCALAPPDATA 'Telio/updates'
    if ($release -or $androidRelease) { New-Item -ItemType Directory -Path $directory -Force | Out-Null }
    if ($release) {
        $tag = $release.tag_name
        try {
            $digest = Save-Asset $asset (Join-Path $directory "$tag.exe")
            [Console]::WriteLine("READY|$tag|$digest")
        } catch {
            [Console]::WriteLine('WINERROR|' + ($_.Exception.Message -replace '[\r\n|]+', ' '))
        }
    } else { [Console]::WriteLine('CURRENT') }
    if ($androidRelease) {
        $tag = $androidRelease.tag_name
        try {
            $digest = Save-Asset $androidAsset (Join-Path $directory "android-$tag.apk")
            [Console]::WriteLine("APK|$tag|$digest")
        } catch {
            [Console]::WriteLine('APKERROR|' + ($_.Exception.Message -replace '[\r\n|]+', ' '))
        }
    }
} catch {
    [Console]::Error.WriteLine($_.Exception.Message)
    exit 1
}
