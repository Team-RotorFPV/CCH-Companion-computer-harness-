$ErrorActionPreference = 'Stop'
$homeWSL = '/home/sarthak/.local/share/rotor-sitl'
wsl.exe -d Ubuntu -- bash -c 'cd ~/.local/share/rotor-sitl && flock -n session.lock true'
if ($LASTEXITCODE -eq 0) {
    Start-Process -WindowStyle Hidden -FilePath wsl.exe -ArgumentList "-d Ubuntu -- bash $homeWSL/start"
}
Start-Process -WindowStyle Hidden -WorkingDirectory $PSScriptRoot -FilePath "$PSScriptRoot\.venv\Scripts\python.exe" -ArgumentList 'tests/open_sitl.py'
