# Mette l'app Occhiali sull'iPhone e la tiene viva da sola: gratis, via Wi-Fi, senza App Store.
# Uso: installa.ps1 Occhiali.ipa    (la prima volta con il cavo; Apple ID e codice li scrive Anas)
param([Parameter(Mandatory)][string]$App, [switch]$SoloControllo)
$ErrorActionPreference = 'Stop'
$App = (Resolve-Path $App).Path
Set-Location $PSScriptRoot
$env:ALTKEEPER_LANG = 'it'
$porta = 8799
function Test-Porta([int]$n) { $c = New-Object Net.Sockets.TcpClient; try { $c.Connect('127.0.0.1', $n); $true } catch { $false } finally { $c.Close() } }

$pronta = (& python prepara.py $App | Select-Object -Last 1)
if ($LASTEXITCODE -ne 0) { throw 'Non riesco a preparare l''app.' }
Write-Host "App pronta: $pronta"

if ($SoloControllo) { & .\altkeeper.exe version; Write-Host "Dispositivi Apple in ascolto: $(Test-Porta 27015)"; exit 0 }

if (-not (Test-Path rp-pairing.plist)) {
    Write-Host 'Collega l''iPhone col cavo, sbloccalo e tocca Autorizza.'
    if (-not (Test-Porta 27015)) { Start-Process 'shell:AppsFolder\AppleInc.AppleDevices_nzyj5cx40ttqa!App' }
    for ($i = 0; $i -lt 60 -and -not (Test-Porta 27015); $i++) { Start-Sleep 2 }
    $env:USBMUXD_SOCKET_ADDRESS = '127.0.0.1:27015'
    for ($i = 0; $i -lt 720; $i++) {
        $detto = & cmd /c '.\altkeeper.exe pair-usb 2>&1'
        if ($LASTEXITCODE -eq 0) { break }
        if ("$detto" -ne $prima) { Write-Host "Aspetto l'iPhone... $detto"; $prima = "$detto" }
        Start-Sleep 5
    }
    if (-not (Test-Path rp-pairing.plist)) { throw 'L''iPhone non si è abbinato.' }
    Write-Host 'iPhone abbinato.'
}
if (-not (Test-Path account.json)) {
    $id = Read-Host 'Apple ID'
    # Tre prove e basta: troppi sbagli di fila bloccano l'Apple ID.
    for ($i = 1; $i -le 3; $i++) {
        Write-Host 'Mentre scrivi la password non si vede niente: è normale. Alla fine premi Invio.'
        & .\altkeeper.exe login $id
        if ($LASTEXITCODE -eq 0) { break }
        if ($i -lt 3) { Write-Host 'Non è andata: riprova.' }
    }
    if (-not (Test-Path account.json)) { throw 'Apple non ha accettato l''accesso.' }
}

$servizio = Start-Process .\altkeeper.exe -ArgumentList "serve --bind 127.0.0.1:$porta" -WindowStyle Hidden -PassThru
try {
    for ($i = 0; $i -lt 40 -and -not (Test-Porta $porta); $i++) { Start-Sleep -Milliseconds 500 }
    $esito = & curl.exe -s -H 'X-Requested-With: altkeeper' -F "ipa=@`"$pronta`"" "http://127.0.0.1:$porta/api/install" | ConvertFrom-Json
    if ($esito.error) { throw $esito.error }
    $viste = 0
    do {
        Start-Sleep 2
        $lavoro = (Invoke-RestMethod "http://127.0.0.1:$porta/api/state").job
        @($lavoro.lines) | Select-Object -Skip $viste | ForEach-Object { Write-Host $_ }
        $viste = @($lavoro.lines).Count
    } while ($lavoro.running)
    if (-not $lavoro.ok) { throw 'L''app non si è installata: il motivo è nell''ultima riga qui sopra.' }
} finally { Stop-Process -Id $servizio.Id -ErrorAction SilentlyContinue; Remove-Item $pronta -ErrorAction SilentlyContinue }

# Ogni sera il PC allunga la vita dell'app; se era spento lo fa appena si riaccende.
$azione = New-ScheduledTaskAction -Execute powershell.exe -Argument "-NoProfile -WindowStyle Hidden -ExecutionPolicy Bypass -File `"$PSScriptRoot\rinnova.ps1`""
$quando = New-ScheduledTaskTrigger -Daily -At 21:17
$come = New-ScheduledTaskSettingsSet -StartWhenAvailable -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit (New-TimeSpan -Minutes 15) -RestartCount 3 -RestartInterval (New-TimeSpan -Minutes 30)
Register-ScheduledTask -TaskName 'Occhiali: rinnovo app' -Action $azione -Trigger $quando -Settings $come -Force | Out-Null
Write-Host 'Fatto: l''app è sull''iPhone e si rinnova da sola.'
