# Run this to prepare a release. Raise "version" in Cargo.toml first.
$ErrorActionPreference = "Stop"
cargo build --release
if ($LASTEXITCODE -ne 0) { throw "build failed" }
New-Item -ItemType Directory -Force release | Out-Null
Copy-Item target\release\clipper.exe release\Monday.Clip.exe -Force
$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
$hash = (Get-FileHash release\Monday.Clip.exe -Algorithm SHA256).Hash.ToLower()
Set-Content -Path release\version.txt -Value "$version`n$hash" -Encoding ascii
# upload to GitHub (needs GitHub CLI, signed in once with: gh auth login)
gh release create "v$version" release\Monday.Clip.exe release\version.txt --repo Nyoibo06/monday-clip --title "Monday.Clip $version" --notes "Monday.Clip $version"
if ($LASTEXITCODE -ne 0) { throw "upload failed" }
Write-Host "Published v$version"
