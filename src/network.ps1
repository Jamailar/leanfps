$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$owned = @()
try {
    Import-Module "$PSHOME\Modules\NetQos\NetQos.psd1"
    foreach ($exe in @('OneDrive.exe','Dropbox.exe','GoogleDriveFS.exe')) {
        $name = 'LeanFPS-' + [guid]::NewGuid().ToString('N')
        New-NetQosPolicy -Name $name -PolicyStore ActiveStore -AppPathNameMatchCondition $exe -ThrottleRateActionBitsPerSecond $limit -Confirm:$false | Out-Null
        $owned += $name
        if (!(Get-NetQosPolicy -Name $name -PolicyStore ActiveStore)) { throw 'Policy not active' }
    }
    [Console]::WriteLine('ready')
    # The sole writer belongs to LeanFPS. Closing it (including a crash) ends the lease.
    [void][Console]::In.ReadLine()
} finally {
    $failed = $false
    foreach ($name in $owned) {
        try {
            Remove-NetQosPolicy -Name $name -PolicyStore ActiveStore -Confirm:$false
            if (Get-NetQosPolicy -PolicyStore ActiveStore | Where-Object { $_.Name -eq $name }) { $failed = $true }
        }
        catch { $failed = $true }
    }
    if ($failed) { [Console]::WriteLine('cleanup-failed'); throw 'QoS cleanup failed' }
}
