# Lo lancia Windows ogni sera: rinnova quello che scade entro 4 giorni e scrive com'è andata.
Set-Location $PSScriptRoot
$env:ALTKEEPER_LANG = 'it'
$righe = & cmd /c '.\altkeeper.exe renew --min-days 4 2>&1'
$esito = $LASTEXITCODE
@("=== $(Get-Date -Format 'yyyy-MM-dd HH:mm')") + $righe + "esito: $esito" | Add-Content rinnovi.log -Encoding utf8
exit $esito
