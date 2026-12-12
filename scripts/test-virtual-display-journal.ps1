param()
$ErrorActionPreference='Stop'
$workspace=[IO.Path]::GetFullPath([IO.Path]::Combine($PSScriptRoot,'..'))
$source=[IO.Path]::Combine($workspace,'component-tools','ConfigureVirtualDisplay.ps1')
$tokens=$null
$parseErrors=$null
$ast=[Management.Automation.Language.Parser]::ParseFile($source,[ref]$tokens,[ref]$parseErrors)
if($parseErrors.Count){throw 'production-script-parse-error'}
# Import the unchanged production functions, including the actual File.Replace call.
foreach($name in @('Phase','Fail','NoReparse','WriteState')) {
    $node=$ast.Find({param($item) $item -is [Management.Automation.Language.FunctionDefinitionAst] -and $item.Name -eq $name},$true)
    if($null -eq $node){throw 'production-function-missing'}
    . ([scriptblock]::Create($node.Extent.Text))
}
$root=[IO.Path]::Combine($workspace,'.work','virtual-display-evaluation','journal Chinese 空格 regression')
[IO.Directory]::CreateDirectory($root) | Out-Null
$script:stateFile=[IO.Path]::Combine($root,'state.json')
$script:state=[pscustomobject]@{schema=1;counter=1}
if([IO.File]::Exists($script:stateFile)){[IO.File]::Delete($script:stateFile)}
WriteState
if(([IO.File]::ReadAllText($script:stateFile) | ConvertFrom-Json).counter -ne 1){throw 'first-write-failed'}
$script:state.counter=2
WriteState
if(([IO.File]::ReadAllText($script:stateFile) | ConvertFrom-Json).counter -ne 2){throw 'atomic-replace-failed'}
if([IO.File]::Exists($script:stateFile+'.tmp')){throw 'temporary-file-left'}
[Console]::WriteLine((@{passed=2;productionFunctions=$true;realFileReplace=$true;driverChanges=$false} | ConvertTo-Json -Compress))
