# Controlla la sintassi di tutta l'app sul PC, senza Mac.
$env:Path = [Environment]::GetEnvironmentVariable('Path','User') + ';' + [Environment]::GetEnvironmentVariable('Path','Machine')
$f = Get-ChildItem "$PSScriptRoot\Lens" -Recurse -Filter *.swift | ForEach-Object FullName
swiftc -frontend -parse -enable-bare-slash-regex -swift-version 6 $f
"uscita $LASTEXITCODE"
