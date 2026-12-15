param(
    [string]$Sdk = $env:ANDROID_HOME,
    [string]$Jdk = $env:JAVA_HOME,
    [string]$Manifest,
    [string]$OutputApk
)

$ErrorActionPreference = 'Stop'
if (-not $Sdk) { $Sdk = $env:ANDROID_SDK_ROOT }
if (-not $Sdk) { $Sdk = Join-Path $env:LOCALAPPDATA 'Android/Sdk' }

function Invoke-Tool($Program, [string[]]$Arguments) {
    & $Program @Arguments
    if ($LASTEXITCODE -ne 0) { throw "Derleme komutu başarısız: $Program ($LASTEXITCODE)" }
}

function Find-JavaTool($Name) {
    if ($Jdk) { return Join-Path $Jdk "bin/$Name.exe" }
    return (Get-Command "$Name.exe" -ErrorAction Stop).Source
}

$platform = Get-ChildItem (Join-Path $Sdk 'platforms') -Directory |
    Where-Object { $_.Name -match '^android-(\d+)(\.\d+)*$' -and [int]$Matches[1] -ge 35 -and (Test-Path (Join-Path $_.FullName 'android.jar')) } |
    Sort-Object { [version](($_.Name -replace '^android-', '') + '.0') } -Descending | Select-Object -First 1
$tools = Get-ChildItem (Join-Path $Sdk 'build-tools') -Directory |
    Where-Object { $_.Name -match '^\d+\.\d+\.\d+$' -and [version]$_.Name -ge [version]'35.0.0' -and (Test-Path (Join-Path $_.FullName 'aapt2.exe')) } |
    Sort-Object { [version]$_.Name } -Descending | Select-Object -First 1
if (-not $platform -or -not $tools) { throw 'Android SDK platformu (35+) ve Build Tools (35+) gerekiyor.' }

if ($Jdk) { $env:JAVA_HOME = $Jdk }
$javac = Find-JavaTool javac
$jar = Find-JavaTool jar
$keytool = Find-JavaTool keytool
$androidJar = Join-Path $platform.FullName 'android.jar'
$aapt = Join-Path $tools.FullName 'aapt2.exe'
$d8 = Join-Path $tools.FullName 'd8.bat'
$zipalign = Join-Path $tools.FullName 'zipalign.exe'
$apksigner = Join-Path $tools.FullName 'apksigner.bat'
$android = Join-Path $PSScriptRoot 'android'
$work = Join-Path $PSScriptRoot '.build'
$dist = Join-Path $PSScriptRoot 'dist'
if (-not $Manifest) { $Manifest = Join-Path $android 'AndroidManifest.xml' }
if (-not $OutputApk) { $OutputApk = Join-Path $dist 'Telio-Android.apk' }
$run = Join-Path $work ('android-' + [Guid]::NewGuid().ToString('N'))
$classes = Join-Path $run 'classes'
$dex = Join-Path $run 'dex'
New-Item -ItemType Directory -Force -Path $classes, $dex, $dist | Out-Null

try {
    $resources = Join-Path $run 'resources.zip'
    $rawApk = Join-Path $run 'unsigned.apk'
    $alignedApk = Join-Path $run 'aligned.apk'
    $signedApk = Join-Path $run 'signed.apk'
    $classJar = Join-Path $run 'classes.jar'
    $key = Join-Path $work 'telio-signing.p12'
    $res = Join-Path $android 'res'
    Invoke-Tool $aapt @('compile', '--dir', $res, '-o', $resources)
    Invoke-Tool $aapt @('link', '-I', $androidJar, '--manifest', $manifest, '--java', $run, '-o', $rawApk, $resources)

    $sources = Get-ChildItem (Join-Path $android 'src'), (Join-Path $run 'io') -Recurse -Filter '*.java' | ForEach-Object FullName
    Invoke-Tool $javac (@('--release', '8', '-Xlint:-options', '-encoding', 'UTF-8', '-classpath', $androidJar, '-d', $classes) + $sources)
    Invoke-Tool $jar @('cf', $classJar, '-C', $classes, '.')
    Invoke-Tool $d8 @('--release', '--min-api', '23', '--lib', $androidJar, '--output', $dex, $classJar)
    Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
    $archive = [System.IO.Compression.ZipFile]::Open($rawApk, [System.IO.Compression.ZipArchiveMode]::Update)
    try {
        [System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile($archive, (Join-Path $dex 'classes.dex'), 'classes.dex') | Out-Null
    } finally {
        $archive.Dispose()
    }

    if (-not (Test-Path -LiteralPath $key)) {
        Invoke-Tool $keytool @('-genkeypair', '-keystore', $key, '-storetype', 'PKCS12', '-storepass', 'android', '-alias', 'telio', '-keyalg', 'RSA', '-keysize', '2048', '-validity', '10000', '-dname', 'CN=Telio Local Build')
    }
    Invoke-Tool $zipalign @('-f', '4', $rawApk, $alignedApk)
    Invoke-Tool $apksigner @('sign', '--ks', $key, '--ks-pass', 'pass:android', '--ks-key-alias', 'telio', '--v4-signing-enabled', 'false', '--out', $signedApk, $alignedApk)
    Invoke-Tool $apksigner @('verify', '--verbose', $signedApk)
    Copy-Item -LiteralPath $signedApk -Destination $OutputApk -Force
} finally {
    # The temporary directory is a direct child of the project's build directory.
    $resolvedWork = (Resolve-Path -LiteralPath $work).Path
    $resolvedRun = (Resolve-Path -LiteralPath $run).Path
    if ((Split-Path -Parent $resolvedRun) -eq $resolvedWork -and (Split-Path -Leaf $resolvedRun) -match '^android-[0-9a-f]{32}$') {
        Remove-Item -LiteralPath $resolvedRun -Recurse -Force
    }
}
