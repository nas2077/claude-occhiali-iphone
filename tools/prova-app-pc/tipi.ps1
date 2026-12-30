$env:Path = [Environment]::GetEnvironmentVariable('Path','User') + ';' + [Environment]::GetEnvironmentVariable('Path','Machine'); $env:SDKROOT=[Environment]::GetEnvironmentVariable('SDKROOT','User')
Set-Location $PSScriptRoot
swiftc -typecheck -wmo -swift-version 6 -enable-bare-slash-regex -module-name Lens -I mod '@elenco.txt' 2> esito.txt
