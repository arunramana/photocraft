# Gets the two AI models WitchCraft needs (about 230 MB) and tells PhotoCraft where they are.
# Everything goes in %LOCALAPPDATA%\ArtCraft. Nothing is sent anywhere.
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

$root = Join-Path $env:LOCALAPPDATA 'ArtCraft'
$ai = Join-Path $root 'ai'
$models = Join-Path $root 'models'
$store = Join-Path $ai 'connections.json'
if (Test-Path $store) {
    Write-Host "You already have AI settings in $store, so nothing was changed."
    exit 1
}

$hf = 'https://huggingface.co'
$depth = "$hf/onnx-community/depth-anything-v2-small/resolve/4472b7362082ad9968fee890ca0f1e5aca36b93d/onnx/model.onnx"
$sam = "$hf/cstr/sam2.1-hiera-tiny-ONNX/resolve/12bdf0f712731bd0b52ccbff807683ce49b726b9"
$files = @(
    @{ url = $depth; to = 'depth_anything/depth-anything-v2-small.onnx'; sha = 'afb6a5c28f3b6bf1618c6e43f02073ef9dfdc70e937502d51603e57b0a1df10c' },
    @{ url = "$sam/encoder.onnx"; to = 'sam21_onnx/encoder.onnx'; sha = '4fda6e68561e27808cedffa8689749a622bba5f11ba66f4ca4e3a8a9f6360db5' },
    @{ url = "$sam/decoder.onnx"; to = 'sam21_onnx/decoder.onnx'; sha = '0ae944e08e55814c19afa4d143ef07b1a3dbad2decd77c15ec3ab220b9f57247' }
)
foreach ($f in $files) {
    $path = Join-Path $models $f.to
    New-Item -ItemType Directory -Force (Split-Path $path) | Out-Null
    if (-not ((Test-Path $path) -and (Get-FileHash $path).Hash -eq $f.sha)) {
        Write-Host "Downloading $($f.to) ..."
        Invoke-WebRequest $f.url -OutFile $path -UseBasicParsing
        if ((Get-FileHash $path).Hash -ne $f.sha) { throw "$($f.to) did not download properly. Run this again." }
    }
}

function Connection($id, $model, $file, $capability, $accepts, $requires) {
    @{
        id = $id; label = $id; provider = 'rten'; locality = 'local'; billing = 'free'; enabled = $true
        auth = @{ kind = 'none' }
        models = @(@{
            id = $model; label = $model; local_file = (Join-Path $models $file).Replace('\', '/')
            capabilities = @(@{
                capability = $capability; accepts = $accepts; max_outputs = 1; requires = $requires
                features = @{ streaming = $false; structured_output = $false; tools = $false }
            })
        })
    }
}
$json = @{
    schema_version = 1
    apps = @{}
    connections = @(
        (Connection 'local-surface-depth-rten' 'depth-anything-v2-small' $files[0].to 'image.depth' @{ source = 1 } @()),
        (Connection 'local-select-subject-rten' 'sam21' $files[1].to 'image.segment' @{ source = 1; prompt = 1 } @('source'))
    )
    defaults = @(
        @{ role = 'surface-depth'; connection = 'local-surface-depth-rten'; model = 'depth-anything-v2-small' },
        @{ role = 'select-subject'; connection = 'local-select-subject-rten'; model = 'sam21' }
    )
} | ConvertTo-Json -Depth 12
New-Item -ItemType Directory -Force $ai | Out-Null
[IO.File]::WriteAllText($store, $json)   # no byte order mark, which PhotoCraft could not read
Write-Host 'Done. Restart PhotoCraft, pick the Brush and tick On Surfaces.'
