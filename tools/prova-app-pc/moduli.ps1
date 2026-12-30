$env:Path = [Environment]::GetEnvironmentVariable('Path','User') + ';' + [Environment]::GetEnvironmentVariable('Path','Machine'); $env:SDKROOT=[Environment]::GetEnvironmentVariable('SDKROOT','User')
Set-Location $PSScriptRoot
foreach ($m in $args) { swiftc -parse-as-library -swift-version 5 -emit-module -module-name $m -I mod -o "mod\$m.swiftmodule" "finti\$m.swift" }
