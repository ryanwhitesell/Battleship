# Builds the WASM client and assembles ./web (index.html is already there).
#   .\build-web.ps1          # release build
# Windows PowerShell 5.1 turns cargo's stderr progress output into errors under
# "Stop", so native commands are checked via $LASTEXITCODE instead.
$ErrorActionPreference = "Continue"
Set-Location $PSScriptRoot

cargo build -p battleship-client --release --target wasm32-unknown-unknown
if ($LASTEXITCODE -ne 0) { throw "client build failed" }

Copy-Item "target/wasm32-unknown-unknown/release/battleship.wasm" "web/battleship.wasm" -Force

# The macroquad JS runtime lives inside the crates themselves, so the bundle
# always matches the exact crate versions in Cargo.lock.
$meta = (cargo metadata --format-version 1 --filter-platform wasm32-unknown-unknown 2>$null) | ConvertFrom-Json
function CrateDir($name) {
    $p = $meta.packages | Where-Object { $_.name -eq $name } | Select-Object -First 1
    if (-not $p) { throw "crate $name not found" }
    Split-Path $p.manifest_path
}
$gl    = Get-Content (Join-Path (CrateDir "miniquad") "js/gl.js") -Raw
$audio = Get-Content (Join-Path (CrateDir "quad-snd") "js/audio.js") -Raw
$mine  = Get-Content "web/bs_plugin.js" -Raw
$bundle = $gl + "`n;`n" + $audio + "`n;`n" + $mine
[System.IO.File]::WriteAllText((Join-Path $PWD "web/mq_js_bundle.js"), $bundle, (New-Object System.Text.UTF8Encoding($false)))

$size = [math]::Round((Get-Item "web/battleship.wasm").Length / 1MB, 2)
Write-Host "web/ ready (battleship.wasm = $size MB). Run: cargo run -p battleship-server --release"
