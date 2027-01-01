# Después de un git push que funcionó, espera las dos corridas de ese commit, ci y names, y si alguna falla
# devuelve con exit 2 un resumen corto (las anotaciones o las primeras líneas con «error»), nunca el log completo.
# al-cerrar.ps1 lo llama con -Commit para el commit subido de la rama, y entonces mira solo las corridas que ya hay.
param([string]$Commit, [switch]$SinEsperar)
$ErrorActionPreference = 'Continue'
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
$raiz = if ($env:CLAUDE_PROJECT_DIR) { $env:CLAUDE_PROJECT_DIR } else { Split-Path (Split-Path $PSScriptRoot) }
Set-Location $raiz

$alCerrar = [bool]$Commit
if (-not $alCerrar) {
    # En UTF-8: con la página de códigos de la consola, una carpeta con tilde llega con otro nombre.
    $entrada = [IO.StreamReader]::new([Console]::OpenStandardInput()).ReadToEnd() | ConvertFrom-Json
    # El "if" de settings.json es best-effort: aquí se confirma que fue un git push, y de qué carpeta.
    if ($entrada.tool_input.command -cnotmatch '(^|[;&|(]\s*)git(\s+-C\s+(?<ruta>"[^"]+"|''[^'']+''|[^\s"'';&|]+))?\s+push\b') { exit 0 }
    if ($Matches.ruta) {
        # Una ruta relativa parte de la carpeta del comando, y Git Bash escribe C:/x como /c/x.
        $ruta = $Matches.ruta.Trim('"''') -replace '^/([a-zA-Z])/', '$1:/'
        Set-Location $entrada.cwd
        if (-not (Test-Path -LiteralPath $ruta)) {
            [Console]::Error.WriteLine("Nadie espera el CI de ese push: no se encontró la carpeta $ruta.")
            exit 2
        }
        Set-Location -LiteralPath $ruta
    }
    # ci.yml corre en push solo en main; fuera de main, sin un PR abierto no hay corrida que esperar.
    $rama = git branch --show-current
    if ($rama -ne 'main' -and -not (gh pr list --head $rama --state open --json number --jq '.[0].number // empty')) { exit 0 }
    $Commit = (git rev-parse HEAD).Trim()
}
# names va primero: es corta, y su resumen no queda detrás de uno largo de ci.
for ($i = 0; $i -lt 12; $i++) {
    $corridas = @('names', 'ci' | ForEach-Object {
        gh run list --commit $Commit --workflow $_ --limit 1 --json databaseId --jq '.[0].databaseId // empty'
    })
    if ($alCerrar -or $corridas.Count -eq 2) { break }
    Start-Sleep -Seconds 10
}
if (-not $alCerrar -and $corridas.Count -lt 2) {
    [Console]::Error.WriteLine("No aparecieron las corridas ci y names de $Commit en 2 minutos.")
    exit 2
}

$texto = foreach ($corrida in $corridas) {
    if (-not $SinEsperar) { gh run watch $corrida --exit-status --interval 30 *> $null }
    $run = gh run view $corrida --json workflowName,status,conclusion,url,jobs | ConvertFrom-Json
    if ($run.conclusion -eq 'success') { continue }
    if ($run.status -ne 'completed') {
        "La corrida $corrida sigue corriendo: $($run.url)"
        continue
    }
    $lineas = @("$($run.workflowName) $($run.conclusion): $($run.url)")
    foreach ($j in @($run.jobs | Where-Object { $_.conclusion -eq 'failure' })) {
        $anotaciones = gh api "repos/{owner}/{repo}/check-runs/$($j.databaseId)/annotations" | ConvertFrom-Json
        foreach ($a in @($anotaciones)) {
            # La anotación genérica del paso que falló no dice nada que no diga el resto.
            if ($a.message -like 'Process completed with exit code*') { continue }
            $lineas += "$($j.name) · $($a.path):$($a.start_line) $(($a.message -split "`n")[0])"
        }
    }
    if ($lineas.Count -eq 1) {
        $lineas += gh run view $corrida --log-failed 2>$null |
            Select-String -Pattern '\berror\b' |
            Where-Object { $_.Line -notmatch 'Process completed with exit code' } |
            Select-Object -First 19 |
            ForEach-Object { (($_.Line -split "`t")[-1]) -replace '^\S+Z ', '' }
    }
    $lineas | Select-Object -First 20
}
if (-not $texto) { exit 0 }
$texto = $texto -join "`n"
if ($texto.Length -gt 2000) { $texto = $texto.Substring(0, 2000) }
[Console]::Error.WriteLine($texto)
exit 2
