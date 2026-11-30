# Read-only hardware probe for the PC Health Check (see SCAN-METHOD.md).
# Every section is wrapped so one failure (e.g. a missing CIM class) only
# leaves that field null. Nothing here changes the system.
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
function Try-Get([scriptblock]$b) { try { & $b } catch { $null } }

$out = [ordered]@{}

$out.gpus = Try-Get { @(Get-CimInstance Win32_VideoController | ForEach-Object {
    [ordered]@{
        name = $_.Name
        vendor = $_.AdapterCompatibility
        driverVersion = $_.DriverVersion
        driverDate = if ($_.DriverDate) { $_.DriverDate.ToString('yyyy-MM-dd') } else { $null }
        pnp = $_.PNPDeviceID
    }
}) }

$out.cpu = Try-Get { $c = Get-CimInstance Win32_Processor | Select-Object -First 1
    [ordered]@{ name = $c.Name.Trim(); cores = $c.NumberOfCores; threads = $c.NumberOfLogicalProcessors } }

$out.ram = Try-Get { @(Get-CimInstance Win32_PhysicalMemory | ForEach-Object {
    [ordered]@{
        gb = [math]::Round($_.Capacity / 1GB, 1)
        speed = $_.Speed
        configured = $_.ConfiguredClockSpeed
        part = if ($_.PartNumber) { $_.PartNumber.Trim() } else { $null }
        maker = $_.Manufacturer
    }
}) }

$out.disks = Try-Get { @(Get-CimInstance -Namespace root\Microsoft\Windows\Storage MSFT_PhysicalDisk | ForEach-Object {
    $d = $_
    $num = [int]$d.DeviceId
    $letters = @(Try-Get { Get-Partition -DiskNumber $num | Where-Object DriveLetter | ForEach-Object { [string]$_.DriveLetter } })
    # The Storage module may present these as numbers or as names.
    $media = [string]$d.MediaType
    $bus = [string]$d.BusType
    [ordered]@{
        name = $d.FriendlyName
        media = if ($media -in '3', 'HDD') { 'HDD' } elseif ($media -in '4', 'SSD') { 'SSD' } elseif ($media -in '5', 'SCM') { 'SSD' } else { 'Unknown' }
        bus = if ($bus -in '7', 'USB') { 'USB' } elseif ($bus -in '11', 'SATA') { 'SATA' } elseif ($bus -in '17', 'NVMe') { 'NVMe' } else { $bus }
        letters = $letters
    }
}) }

$out.os = Try-Get { $o = Get-CimInstance Win32_OperatingSystem
    [ordered]@{ caption = $o.Caption; build = [int]$o.BuildNumber } }

$out.pagefileAuto = Try-Get { (Get-CimInstance Win32_ComputerSystem).AutomaticManagedPagefile }
$out.pagefiles = Try-Get { @(Get-CimInstance Win32_PageFileUsage).Count }

$out.whea = Try-Get { @(Get-WinEvent -FilterHashtable @{ LogName = 'System'; ProviderName = 'Microsoft-Windows-WHEA-Logger'; Level = 1, 2; StartTime = (Get-Date).AddDays(-30) } -MaxEvents 100 -ErrorAction Stop).Count }
if ($null -eq $out.whea) { $out.whea = 0 }

$out.net = Try-Get { @(Get-NetAdapter -Physical | Where-Object Status -eq 'Up' | ForEach-Object {
    [ordered]@{ name = $_.InterfaceDescription; media = [string]$_.PhysicalMediaType; speed = $_.LinkSpeed }
}) }

$out.vbs = Try-Get { $g = Get-CimInstance -Namespace root\Microsoft\Windows\DeviceGuard Win32_DeviceGuard
    [ordered]@{ running = @($g.SecurityServicesRunning); vbs = $g.VirtualizationBasedSecurityStatus } }

$out | ConvertTo-Json -Depth 5 -Compress
