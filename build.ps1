# Release build on this machine. The Windows SDK lacks its registry entry, so neither cargo nor
# vcvars64.bat finds it; the paths are set here instead.
# ponytail: versions hardcoded, update them after a Visual Studio or SDK upgrade.
$k  = "C:\Program Files (x86)\Windows Kits\10"; $v = "10.0.26100.0"
$vc = "C:\Program Files\Microsoft Visual Studio\18\Community\VC\Tools\MSVC\14.52.37025"
$env:LIB     = "$vc\lib\x64;$k\Lib\$v\ucrt\x64;$k\Lib\$v\um\x64"
$env:INCLUDE = "$vc\include;$k\Include\$v\ucrt;$k\Include\$v\um;$k\Include\$v\shared"
$env:PATH    = "$vc\bin\HostX64\x64;$k\bin\$v\x64;$env:PATH"
cargo test --release; if ($LASTEXITCODE -eq 0) { cargo build --release }
