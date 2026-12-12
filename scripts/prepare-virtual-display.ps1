param()
$ErrorActionPreference='Stop'
$ProgressPreference='SilentlyContinue'

function NoReparse([string]$Path){
    $current=$Path
    while(-not [string]::IsNullOrEmpty($current)){
        if([IO.File]::Exists($current) -or [IO.Directory]::Exists($current)){
            if(([IO.File]::GetAttributes($current) -band [IO.FileAttributes]::ReparsePoint) -ne 0){ throw 'reparse-path' }
        }
        $current=[IO.Path]::GetDirectoryName($current)
    }
}
function VerifyHash([string]$File,[string]$Expected){
    NoReparse $File
    if(-not [IO.File]::Exists($File) -or (Get-FileHash -Algorithm SHA256 -LiteralPath $File).Hash -ne $Expected){ throw 'virtual-display-input-hash-mismatch' }
}

$scriptRoot=$PSScriptRoot
if($scriptRoot.StartsWith('\\?\')){ $scriptRoot=$scriptRoot.Substring(4) }
$workspace=[IO.Path]::GetFullPath([IO.Path]::GetDirectoryName($scriptRoot))
$componentRoot=[IO.Path]::Combine($workspace,'component-tools')
$manifest=[IO.File]::ReadAllText([IO.Path]::Combine($componentRoot,'virtual-display-package.json')) | ConvertFrom-Json
$official='https://github.com/VirtualDrivers/Virtual-Display-Driver/releases/download/26.12.3/VirtualDisplayDriver-x64.Driver.Only.zip'
if($manifest.schema -ne 1 -or $manifest.version -ne '26.12.3' -or $manifest.asset -ne $official -or $manifest.assetBytes -ne 189381 -or $manifest.assetSha256 -ne '9238068c6288e05445381e7bfb111d71e1a554d44f5f9293d5156d181c83c066'){
    throw 'virtual-display-manifest-invalid'
}
$cache=[IO.Path]::Combine($workspace,'.work','virtual-display-evaluation')
$archive=[IO.Path]::Combine($cache,'VirtualDisplayDriver-x64.Driver.Only-26.12.3.zip')
$extracted=[IO.Path]::Combine($cache,'verified-package-26.12.3')
$destination=[IO.Path]::Combine($componentRoot,'VirtualDisplayDriver')
foreach($directory in @($cache,$extracted,$destination)){ NoReparse $directory }
[IO.Directory]::CreateDirectory($cache) | Out-Null
$cacheReused=[IO.File]::Exists($archive)
if(-not $cacheReused){
    $temporary=$archive+'.download'
    NoReparse $temporary
    Invoke-WebRequest -UseBasicParsing -Uri $official -OutFile $temporary
    VerifyHash $temporary $manifest.assetSha256
    if((Get-Item -LiteralPath $temporary).Length -ne $manifest.assetBytes){ throw 'virtual-display-archive-size-mismatch' }
    [IO.File]::Move($temporary,$archive)
}
VerifyHash $archive $manifest.assetSha256
if((Get-Item -LiteralPath $archive).Length -ne $manifest.assetBytes){ throw 'virtual-display-archive-size-mismatch' }

Add-Type -AssemblyName System.IO.Compression.FileSystem
Add-Type -TypeDefinition ([IO.File]::ReadAllText([IO.Path]::Combine($componentRoot,'VirtualDisplayDevice.cs')))
[IO.Directory]::CreateDirectory($extracted) | Out-Null
$zip=[IO.Compression.ZipFile]::OpenRead($archive)
try {
    foreach($name in @('MttVDD.inf','MttVDD.cat','MttVDD.dll')){
        $entries=@($zip.Entries | Where-Object { $_.FullName -ceq $name })
        if($entries.Count -ne 1){ throw 'virtual-display-archive-layout-invalid' }
        $file=[IO.Path]::Combine($extracted,$name)
        NoReparse $file
        [IO.Compression.ZipFileExtensions]::ExtractToFile($entries[0],$file,$true)
        VerifyHash $file $manifest.files.PSObject.Properties[$name].Value
    }
}
finally { $zip.Dispose() }
foreach($name in @('MttVDD.cat','MttVDD.dll')){
    $signature=Get-AuthenticodeSignature -LiteralPath ([IO.Path]::Combine($extracted,$name))
    if($signature.Status -ne 'Valid' -or $null -eq $signature.SignerCertificate -or $signature.SignerCertificate.Thumbprint -ne $manifest.signerThumbprint){ throw 'virtual-display-input-signature-invalid' }
}
$catalog=[IO.Path]::Combine($extracted,'MttVDD.cat')
[LLRemote.VirtualDisplayDevice]::VerifyCatalogMember($catalog,[IO.Path]::Combine($extracted,'MttVDD.inf'))
[LLRemote.VirtualDisplayDevice]::VerifyCatalogMember($catalog,[IO.Path]::Combine($extracted,'MttVDD.dll'))
[IO.Directory]::CreateDirectory($destination) | Out-Null
foreach($name in @('MttVDD.inf','MttVDD.cat','MttVDD.dll')){
    $file=[IO.Path]::Combine($destination,$name)
    NoReparse $file
    [IO.File]::Copy([IO.Path]::Combine($extracted,$name),$file,$true)
    VerifyHash $file $manifest.files.PSObject.Properties[$name].Value
}
@{version=$manifest.version;preparedFiles=3;archiveCacheReused=$cacheReused;archiveHashVerified=$true;fileHashesVerified=$true;signatureAndCatalogMembershipVerified=$true;driverInstalled=$false;systemChanged=$false} | ConvertTo-Json -Depth 4

# Windows 10 uses the separately pinned signed compatibility input. Only driver
# files are included; the upstream companion application is never distributed.
$legacyManifest=[IO.File]::ReadAllText([IO.Path]::Combine($componentRoot,'virtual-display-win10-package.json')) | ConvertFrom-Json
$legacyOfficial='https://github.com/VirtualDrivers/Virtual-Display-Driver/releases/download/24.12.24/Signed-Driver-v24.12.24-x64.zip'
if($legacyManifest.schema -ne 1 -or $legacyManifest.version -ne '24.12.24' -or $legacyManifest.asset -ne $legacyOfficial -or
    $legacyManifest.assetBytes -ne 134079 -or $legacyManifest.assetSha256 -ne 'f93e7ce3d640c83c419b1b72d2c83b2d8e34d83e8b7ba11f3328a40d2da82fa4'){throw 'virtual-display-manifest-invalid'}
$legacyArchive=[IO.Path]::Combine($cache,'Signed-Driver-v24.12.24-x64.zip')
$legacyExtracted=[IO.Path]::Combine($cache,'verified-package-24.12.24')
$legacyDestination=[IO.Path]::Combine($destination,'Windows10')
foreach($directory in @($legacyExtracted,$legacyDestination)){NoReparse $directory}
$legacyCacheReused=[IO.File]::Exists($legacyArchive)
if(-not $legacyCacheReused){
    $temporary=$legacyArchive+'.download'
    NoReparse $temporary
    Invoke-WebRequest -UseBasicParsing -Uri $legacyOfficial -OutFile $temporary
    VerifyHash $temporary $legacyManifest.assetSha256
    if((Get-Item -LiteralPath $temporary).Length -ne $legacyManifest.assetBytes){throw 'virtual-display-archive-size-mismatch'}
    [IO.File]::Move($temporary,$legacyArchive)
}
VerifyHash $legacyArchive $legacyManifest.assetSha256
if((Get-Item -LiteralPath $legacyArchive).Length -ne $legacyManifest.assetBytes){throw 'virtual-display-archive-size-mismatch'}
[IO.Directory]::CreateDirectory($legacyExtracted) | Out-Null
$legacyZip=[IO.Compression.ZipFile]::OpenRead($legacyArchive)
try{
    foreach($name in @('MttVDD.inf','MttVDD.cat','MttVDD.dll')){
        $entries=@($legacyZip.Entries | Where-Object {$_.FullName -ieq $name})
        if($entries.Count -ne 1){throw 'virtual-display-archive-layout-invalid'}
        $file=[IO.Path]::Combine($legacyExtracted,$name)
        NoReparse $file
        [IO.Compression.ZipFileExtensions]::ExtractToFile($entries[0],$file,$true)
        VerifyHash $file $legacyManifest.files.PSObject.Properties[$name].Value
    }
}finally{$legacyZip.Dispose()}
foreach($name in @('MttVDD.cat','MttVDD.dll')){
    $signature=Get-AuthenticodeSignature -LiteralPath ([IO.Path]::Combine($legacyExtracted,$name))
    if($signature.Status -ne 'Valid' -or $null -eq $signature.SignerCertificate -or $signature.SignerCertificate.Thumbprint -ne $legacyManifest.signerThumbprint){throw 'virtual-display-input-signature-invalid'}
}
$catalog=[IO.Path]::Combine($legacyExtracted,'MttVDD.cat')
[LLRemote.VirtualDisplayDevice]::VerifyCatalogMember($catalog,[IO.Path]::Combine($legacyExtracted,'MttVDD.inf'))
[LLRemote.VirtualDisplayDevice]::VerifyCatalogMember($catalog,[IO.Path]::Combine($legacyExtracted,'MttVDD.dll'))
[IO.Directory]::CreateDirectory($legacyDestination) | Out-Null
foreach($name in @('MttVDD.inf','MttVDD.cat','MttVDD.dll')){
    $file=[IO.Path]::Combine($legacyDestination,$name)
    NoReparse $file
    [IO.File]::Copy([IO.Path]::Combine($legacyExtracted,$name),$file,$true)
    VerifyHash $file $legacyManifest.files.PSObject.Properties[$name].Value
}
@{version=$legacyManifest.version;preparedFiles=3;archiveCacheReused=$legacyCacheReused;archiveHashVerified=$true;fileHashesVerified=$true;signatureAndCatalogMembershipVerified=$true;driverInstalled=$false;systemChanged=$false} | ConvertTo-Json -Depth 4
