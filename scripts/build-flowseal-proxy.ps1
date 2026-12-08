param(
    [Parameter(Mandatory)] [string] $Python
)

$ErrorActionPreference = 'Stop'
$root = Join-Path $PSScriptRoot '..'
$sourceUrl = 'https://codeload.github.com/Flowseal/tg-ws-proxy/zip/3fc8b9e'
$sourceHash = '6951E8FEC5B9C64C9FDF5384EDDE36F1369C217C5E7313142BD3F37664E9AF0B'
$work = New-Item -ItemType Directory -Force (Join-Path $root 'src-tauri/target/flowseal-v1.12.0')
$archive = Join-Path $work.FullName 'source.zip'
if (!(Test-Path -LiteralPath $archive)) {
    Invoke-WebRequest -Uri $sourceUrl -OutFile $archive
}
if ((Get-FileHash -LiteralPath $archive).Hash -cne $sourceHash) {
    throw 'Unexpected Flowseal source archive digest'
}
Expand-Archive -LiteralPath $archive -DestinationPath $work.FullName -Force
$source = Join-Path $work.FullName 'tg-ws-proxy-3fc8b9e'
$dist = Join-Path $work.FullName 'dist'
# Build with CPython 3.12.13 and the packages in flowseal-proxy-requirements.txt.
$buildArgs = @(
    '--noconfirm', '--onedir', '--console', '--name', 'tg-ws-proxy',
    '--contents-directory', 'flowseal-runtime',
    '--paths', $source, '--distpath', $dist, '--specpath', $work.FullName,
    '--workpath', (Join-Path $work.FullName 'build'), (Join-Path $PSScriptRoot 'flowseal-proxy.py')
)
& $Python -m PyInstaller @buildArgs
if ($LASTEXITCODE -ne 0) { throw 'PyInstaller failed' }
$exe = Join-Path $dist 'tg-ws-proxy/tg-ws-proxy.exe'
if ((& $exe --version) -cne 'Flowseal v1.12.0' -or $LASTEXITCODE -ne 0) {
    throw 'Unexpected proxy version'
}
Get-FileHash -LiteralPath $exe
