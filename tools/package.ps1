# Makes dist\Panorama-VERSION.zip, ready to send to someone. Builds in its own folder, so Panorama can stay open.
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
Push-Location $root
$flags = $env:CARGO_ENCODED_RUSTFLAGS
try {
    $cargo = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { "$env:USERPROFILE\.cargo" }
    # The second and third keep this PC's folder names out of the exe.
    $env:CARGO_ENCODED_RUSTFLAGS = @('-Ctarget-feature=+crt-static', "--remap-path-prefix=$cargo=cargo", "--remap-path-prefix=$root=panorama") -join [char]0x1f
    cargo build --release --locked --bin panorama --target-dir target\package
    if ($LASTEXITCODE) { throw 'The build failed.' }

    $info = cargo metadata --format-version 1 --locked --filter-platform x86_64-pc-windows-msvc | ConvertFrom-Json
    if ($LASTEXITCODE) { throw "Couldn't list the libraries used." }
    $version = ($info.packages | Where-Object name -eq 'panorama').version
    $folder = "$root\dist\Panorama-$version"
    if (Test-Path $folder) { Remove-Item $folder -Recurse -Force }
    New-Item -ItemType Directory "$folder\input" -Force | Out-Null

    Copy-Item target\package\release\panorama.exe, vendor\openvr\openvr_api.dll, assets\panorama.vrmanifest $folder
    Copy-Item assets\input\*.json "$folder\input"
    Copy-Item tools\release-readme.txt "$folder\README.txt"

    # Their licences ask for these to go along with the exe.
    $licences = @("Panorama`n`n" + (Get-Content LICENSE -Raw))
    $licences += "OpenVR`n`n" + (Get-Content vendor\openvr\LICENSE -Raw)
    foreach ($p in $info.packages | Where-Object name -ne 'panorama' | Sort-Object name) {
        $files = @(Get-ChildItem (Split-Path $p.manifest_path) -File | Where-Object Name -match '^licen[sc]e')
        $mit = @($files | Where-Object Name -match 'mit')
        if ($mit) { $files = $mit }
        if (-not $files) { throw "$($p.name) has no licence file." }
        $licences += "$($p.name) $($p.version)`n`n" + (($files | ForEach-Object { Get-Content $_ -Raw }) -join "`n")
    }
    Set-Content "$folder\LICENCES.txt" ($licences -join "`n$('-' * 80)`n`n")

    $exe = [Text.Encoding]::Latin1.GetString([IO.File]::ReadAllBytes("$folder\panorama.exe"))
    if ($exe -match 'VCRUNTIME140') { throw 'The exe still needs the Visual C++ runtime.' }
    if ($exe.Contains($env:USERPROFILE)) { throw "The exe still has this PC's folder names in it." }

    Compress-Archive $folder "$folder.zip" -Force
    Get-Item "$folder.zip"
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS = $flags
    Pop-Location
}
