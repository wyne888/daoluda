$ErrorActionPreference = 'Stop'
python "D:/X_WorkSpace/skill&plugin/guard/ci_gate.py" $PSScriptRoot @args
exit $LASTEXITCODE
