# Compila RustNav y deja el programa listo para usar en la carpeta "RustNav".
$env:Path += ";$env:USERPROFILE\.cargo\bin"
Set-Location $PSScriptRoot

cargo build --release
if ($LASTEXITCODE -ne 0) { throw "La compilación falló" }
# Desde aquí cualquier fallo detiene el script (antes no: cargo escribe su progreso como error).
$ErrorActionPreference = "Stop"

$datos = cargo metadata --format-version 1 --no-deps | ConvertFrom-Json
$salida = Join-Path $datos.target_directory "release"
$destino = Join-Path $PSScriptRoot "RustNav"
New-Item -ItemType Directory -Force $destino | Out-Null

# Windows tarda un momento en soltar el archivo tras cerrar el navegador.
for ($i = 1; ; $i++) {
    try { Copy-Item (Join-Path $salida "navegador.exe") (Join-Path $destino "RustNav.exe") -Force -ErrorAction Stop; break }
    catch {
        if ($i -ge 10) { throw "No se pudo reemplazar RustNav.exe. Cierra el navegador y vuelve a intentarlo." }
        Start-Sleep -Milliseconds 500
    }
}
# Bibliotecas gráficas (ANGLE) que el motor necesita junto al ejecutable.
foreach ($dll in "libEGL.dll", "libGLESv2.dll") {
    $origen = Get-ChildItem (Join-Path $salida "build\mozangle-*\out\$dll"),
        (Join-Path $salida "build\mozangle\*\out\$dll") -ErrorAction SilentlyContinue |
        Sort-Object LastWriteTime -Descending | Select-Object -First 1
    if (-not $origen) { throw "No se encontró $dll" }
    Copy-Item $origen.FullName $destino -Force
}
Write-Host "Listo: $destino\RustNav.exe"