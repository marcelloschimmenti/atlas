# ============================================================================
# ATLAS HUD - Script Build APK Android (Capacitor + Gradle)
# Genera la web app standalone in `mobile_android\www`, aggiorna icone e
# permessi in AndroidManifest.xml, allinea `build.gradle` e compila l'APK.
# ============================================================================

param(
    [string]$Version = ""
)

$ErrorActionPreference = "Stop"
Set-Location -Path $PSScriptRoot

# === 1. Verifica SDK Android & Preparazione Web App Standalone ===
if (-not $env:ANDROID_HOME) {
    $env:ANDROID_HOME = [Environment]::GetEnvironmentVariable("ANDROID_HOME", "User")
}
if (-not $env:ANDROID_HOME -or -not (Test-Path $env:ANDROID_HOME)) {
    throw "ANDROID_HOME non impostata o cartella SDK non trovata."
}

$wwwDir = Join-Path $PSScriptRoot "mobile_android\www"
$wwwStatic = Join-Path $wwwDir "static"
New-Item -ItemType Directory -Force -Path $wwwStatic | Out-Null

# 1. Copia gli asset statici
Copy-Item -Path (Join-Path $PSScriptRoot "static\*") -Destination $wwwStatic -Recurse -Force

# 2. Genera index.html standalone da templates/index.html
$tpl = Get-Content (Join-Path $PSScriptRoot "templates\index.html") -Raw -Encoding UTF8
$tpl = $tpl.Replace("{{ asset_v }}", "1")
$tpl = $tpl.Replace("{{ nome_utente | tojson }}", '""')
$tpl = $tpl.Replace("{{ nome_utente }}", "Utente")
$tpl = $tpl.Replace('href="/static/', 'href="static/')
$tpl = $tpl.Replace('src="/static/', 'src="static/')
$tpl = $tpl.Replace('href="/manifest.json"', 'href="static/manifest.json"')
$tpl = $tpl.Replace(
    '<script src="static/app.js?v=1"></script>',
    "<script>window.ATLAS_STANDALONE = true;</script>`n  <script src=`"static/mobile_standalone.js?v=1`"></script>`n  <script src=`"static/app.js?v=1`"></script>"
)
Set-Content -Path (Join-Path $wwwDir "index.html") -Value $tpl -Encoding UTF8

# === 2. Aggiornamento Icone, Permessi Android & Versione Gradle ===
# 3. Aggiorna icona launcher Android con la Nebulosa di ATLAS (incluso adaptive foreground)
$resDir = Join-Path $PSScriptRoot "mobile_android\android\app\src\main\res"
$iconSrc = Join-Path $PSScriptRoot "static\icon-512.png"
if (Test-Path $iconSrc) {
    $fgTemp = Join-Path $env:TEMP "atlas_ic_foreground.png"
    $fgReady = $false
    try {
        Add-Type -AssemblyName System.Drawing
        $srcImg = [System.Drawing.Image]::FromFile($iconSrc)
        $bmp = New-Object System.Drawing.Bitmap 512, 512
        $g = [System.Drawing.Graphics]::FromImage($bmp)
        $g.Clear([System.Drawing.Color]::Transparent)
        $g.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
        $margin = 64
        $size = 512 - ($margin * 2)
        $g.DrawImage($srcImg, $margin, $margin, $size, $size)
        $g.Dispose()
        $srcImg.Dispose()
        $bmp.Save($fgTemp, [System.Drawing.Imaging.ImageFormat]::Png)
        $bmp.Dispose()
        $fgReady = $true
    } catch {
        $fgReady = $false
    }

    Get-ChildItem $resDir -Directory -Filter "mipmap-*" | ForEach-Object {
        $launcher = Join-Path $_.FullName "ic_launcher.png"
        $launcherRound = Join-Path $_.FullName "ic_launcher_round.png"
        $launcherFg = Join-Path $_.FullName "ic_launcher_foreground.png"
        if (Test-Path $launcher) { Copy-Item $iconSrc $launcher -Force }
        if (Test-Path $launcherRound) { Copy-Item $iconSrc $launcherRound -Force }
        if (Test-Path $launcherFg) {
            if ($fgReady) { Copy-Item $fgTemp $launcherFg -Force }
            else { Copy-Item $iconSrc $launcherFg -Force }
        }
    }
    if (Test-Path $fgTemp) { Remove-Item $fgTemp -Force -ErrorAction SilentlyContinue }
}

# 4. Assicura permessi GPS/Microfono/Rete in AndroidManifest.xml
$manifestPath = Join-Path $PSScriptRoot "mobile_android\android\app\src\main\AndroidManifest.xml"
$manifest = Get-Content $manifestPath -Raw -Encoding UTF8
$perms = @(
    '<uses-permission android:name="android.permission.INTERNET" />',
    '<uses-permission android:name="android.permission.ACCESS_COARSE_LOCATION" />',
    '<uses-permission android:name="android.permission.ACCESS_FINE_LOCATION" />',
    '<uses-permission android:name="android.permission.RECORD_AUDIO" />'
)
foreach ($p in $perms) {
    if ($manifest -notmatch [regex]::Escape($p)) {
        $manifest = $manifest.Replace("<application", "    $p`n    <application")
    }
}
if ($manifest -notmatch "android.intent.action.TTS_SERVICE") {
    $ttsQuery = "    <queries>`n        <intent>`n            <action android:name=`"android.intent.action.TTS_SERVICE`" />`n        </intent>`n    </queries>`n    <application"
    $manifest = $manifest.Replace("<application", $ttsQuery)
}
Set-Content -Path $manifestPath -Value $manifest -Encoding UTF8

# 5. Gestione versione SemVer (build.gradle)
$gradlePath = Join-Path $PSScriptRoot "mobile_android\android\app\build.gradle"
$gradleRaw = (Get-Content $gradlePath -Raw -Encoding UTF8).TrimStart([char]0xFEFF)
if (-not $Version) {
    if ($gradleRaw -match 'versionName\s+"([^"]+)"') {
        $Version = $Matches[1]
    } else {
        $Version = "1.0.0"
    }
} else {
    $gradleRaw = $gradleRaw -replace 'versionName\s+"[^"]+"', "versionName `"$Version`""
    if ($gradleRaw -match 'versionCode\s+(\d+)') {
        $nextCode = ([int]$Matches[1]) + 1
        $gradleRaw = $gradleRaw -replace 'versionCode\s+\d+', "versionCode $nextCode"
    }
    [System.IO.File]::WriteAllText($gradlePath, $gradleRaw, (New-Object System.Text.UTF8Encoding $false))
}

# === 3. Sincronizzazione Capacitor & Compilazione APK Finale ===
# 6. Sincronizza Capacitor e compila APK
$ksProps = Join-Path $PSScriptRoot "mobile_android\android\keystore.properties"
$hasSigning = ($env:ATLAS_KEYSTORE_FILE -and (Test-Path $env:ATLAS_KEYSTORE_FILE)) -or (Test-Path $ksProps)
Push-Location (Join-Path $PSScriptRoot "mobile_android")
npx.cmd cap sync android
Set-Location (Join-Path $PSScriptRoot "mobile_android\android")
if ($hasSigning) {
    .\gradlew.bat assembleRelease
    $apkSrc = Join-Path $PSScriptRoot "mobile_android\android\app\build\outputs\apk\release\app-release.apk"
} else {
    Write-Warning "Nessuna configurazione di firma trovata (keystore.properties / ATLAS_KEYSTORE_FILE): compilo APK debug."
    .\gradlew.bat assembleDebug
    $apkSrc = Join-Path $PSScriptRoot "mobile_android\android\app\build\outputs\apk\debug\app-debug.apk"
}
if ($LASTEXITCODE -ne 0) {
    Pop-Location
    throw "Errore durante la compilazione Gradle."
}
Pop-Location

$apkDir = Join-Path $PSScriptRoot "dists\android"
New-Item -ItemType Directory -Force -Path $apkDir | Out-Null
$apkDst = Join-Path $apkDir "Atlas-v$Version.apk"
if (-not (Test-Path $apkSrc)) {
    throw "APK non trovato in $apkSrc"
}
Copy-Item $apkSrc $apkDst -Force
Write-Host "ANDROID_APK_OK: $apkDst"
