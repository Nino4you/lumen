param(
    [string]$Example = "todo-app",
    [int]$Port = 8080,
    [switch]$Release
)

$script = Join-Path $PSScriptRoot "dev_server.py"
$argsList = @($script, "--example", $Example, "--port", $Port)
if ($Release) {
    $argsList += "--release"
}
python @argsList
exit $LASTEXITCODE
