param([Parameter(Mandatory=$true)][string]$Job, [switch]$Quiet)
$ErrorActionPreference = 'Stop'
$config = Get-Content -LiteralPath $Job -Raw -Encoding UTF8 | ConvertFrom-Json
try {
    $running = Get-Process -Id $config.parentId -ErrorAction SilentlyContinue
    if ($running) { Wait-Process -Id $config.parentId -Timeout 120 -ErrorAction Stop }
    if ((Get-FileHash -LiteralPath $config.package -Algorithm SHA256).Hash -ine $config.sha256) { throw 'O pacote foi alterado depois do download.' }
    if ($config.installed) {
        $log = Join-Path ([IO.Path]::GetDirectoryName($Job)) 'installer.log'
        $arguments = @('/i', ('"{0}"' -f $config.package), '/passive', '/norestart', '/L*v', ('"{0}"' -f $log))
        $process = Start-Process -FilePath (Join-Path $env:SystemRoot 'System32\msiexec.exe') -ArgumentList $arguments -WindowStyle Hidden -Wait -PassThru
        if ($process.ExitCode -notin @(0, 3010)) { throw "Instalacao cancelada ou com erro ($($process.ExitCode)). Log: $log" }
    } else {
        $stage = Join-Path ([IO.Path]::GetDirectoryName($Job)) 'extracted'
        Expand-Archive -LiteralPath $config.package -DestinationPath $stage
        $new = Join-Path $stage 'test-craft.exe'
        if (-not (Test-Path -LiteralPath $new -PathType Leaf)) { throw 'Executavel ausente no pacote.' }
        $applicationRoot = [IO.Path]::GetDirectoryName([IO.Path]::GetFullPath($config.executable))
        $updates = @()
        # Only application-owned files are eligible; never copy data/, settings
        # or arbitrary paths out of the archive into the user's installation.
        foreach ($name in @('test-craft.exe', 'test-craft-mcp.exe', 'README.md', 'SIGNING.md', 'MCP.md', 'mcp-client.example.json', 'LICENSE', 'CREDITS.md', 'release-config.json')) {
            $source = Join-Path $stage $name
            if (-not (Test-Path -LiteralPath $source -PathType Leaf)) { continue }
            $target = if ($name -eq 'test-craft.exe') { [IO.Path]::GetFullPath($config.executable) } else { Join-Path $applicationRoot $name }
            if ((Test-Path -LiteralPath $target) -and -not (Test-Path -LiteralPath $target -PathType Leaf)) { throw "O destino precisa ser um arquivo: $target" }
            $exists = Test-Path -LiteralPath $target -PathType Leaf
            if ($exists) {
                try {
                    $probe = [IO.File]::Open($target, [IO.FileMode]::Open, [IO.FileAccess]::ReadWrite, [IO.FileShare]::None)
                    $probe.Dispose()
                } catch { throw "Feche o Test Craft e desconecte os clientes MCP antes de atualizar. Arquivo em uso: $name" }
            }
            $updates += [pscustomobject]@{ source=$source; target=$target; existed=$exists; backup=($target + '.previous') }
        }
        foreach ($update in $updates) {
            if ($update.existed) { Copy-Item -LiteralPath $update.target -Destination $update.backup -Force }
        }
        $attempted = @()
        try {
            foreach ($update in $updates) {
                $attempted += $update
                Copy-Item -LiteralPath $update.source -Destination $update.target -Force
            }
        } catch {
            $failure = $_.Exception.Message
            $restoreFailures = @()
            [array]::Reverse($attempted)
            foreach ($update in $attempted) {
                try {
                    if ($update.existed) {
                        $same = (Test-Path -LiteralPath $update.target -PathType Leaf) -and
                            ((Get-FileHash -LiteralPath $update.target -Algorithm SHA256).Hash -eq (Get-FileHash -LiteralPath $update.backup -Algorithm SHA256).Hash)
                        if (-not $same) { Copy-Item -LiteralPath $update.backup -Destination $update.target -Force }
                    } elseif (Test-Path -LiteralPath $update.target -PathType Leaf) {
                        Remove-Item -LiteralPath $update.target -Force
                    }
                } catch { $restoreFailures += $update.target }
            }
            if ($restoreFailures.Count) { throw "$failure. Restaure os arquivos .previous em: $($restoreFailures -join ', ')" }
            throw $failure
        }
    }
    [IO.File]::WriteAllText($config.result, 'Atualizacao instalada. Abra o Test Craft novamente.', (New-Object Text.UTF8Encoding $false))
    if (-not $Quiet) {
        Add-Type -AssemblyName PresentationFramework
        [System.Windows.MessageBox]::Show('Atualizacao concluida. Abra o Test Craft novamente.', 'Test Craft') | Out-Null
    }
} catch {
    [IO.File]::WriteAllText($config.result, ('Falha na atualizacao: ' + $_.Exception.Message), (New-Object Text.UTF8Encoding $false))
    if (-not $Quiet) {
        Add-Type -AssemblyName PresentationFramework
        [System.Windows.MessageBox]::Show($_.Exception.Message, 'Test Craft - Atualizacao') | Out-Null
    }
    exit 1
}
