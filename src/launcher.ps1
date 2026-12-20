# Invoked only by a manual button. Do not suspend a process, send keys or click coordinates.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes
$p = @(Get-Process -Name $launcher -ErrorAction SilentlyContinue | Where-Object { $_.MainWindowHandle -ne 0 })
if ($p.Count -ne 1) { exit 3 }
$window = [System.Windows.Automation.AutomationElement]::FromHandle($p[0].MainWindowHandle)
if (!$window -or $window.Current.ProcessId -ne $p[0].Id) { exit 3 }
$condition = [System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::ControlTypeProperty,[System.Windows.Automation.ControlType]::Button)
$buttons = $window.FindAll([System.Windows.Automation.TreeScope]::Descendants,$condition)
$labels = if ($resume) { @('Resume all downloads','Resume downloads','恢复所有下载','继续全部下载','恢复下载') } else { @('Pause all downloads','Pause downloads','暂停所有下载','暂停全部下载','暂停下载') }
$matchesList = @($buttons | Where-Object { $_.Current.IsEnabled -and !$_.Current.IsOffscreen -and $labels -contains $_.Current.Name.Trim() })
if ($matchesList.Count -ne 1) {exit 4}
$pattern = $matchesList[0].GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern)
$pattern.Invoke()
exit 0
