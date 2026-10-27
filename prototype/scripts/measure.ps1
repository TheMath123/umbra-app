# Critério 6: RAM e tempo até a janela responder, para comparar o Umbra
# atual (Tauri + WebView2) com o protótipo nativo.
#
# Uso (com o app JÁ aberto, ocioso, com o mesmo documento):
#   .\measure.ps1 -Name umbra            # app Tauri atual
#   .\measure.ps1 -Name umbra-gpui       # protótipo
#
# Soma o working set do processo e dos filhos (msedgewebview2 entra na conta
# do app Tauri — é parte do custo real dele).
param([Parameter(Mandatory)][string]$Name)

$root = Get-Process -Name $Name -ErrorAction Stop | Select-Object -First 1
$ids = @($root.Id)
$children = Get-CimInstance Win32_Process | Where-Object { $_.ParentProcessId -in $ids }
$procs = @($root) + @($children | ForEach-Object { Get-Process -Id $_.ProcessId -ErrorAction SilentlyContinue })

$total = ($procs | Measure-Object WorkingSet64 -Sum).Sum
[pscustomobject]@{
    App       = $Name
    Processes = $procs.Count
    TotalMB   = [math]::Round($total / 1MB, 1)
    Detail    = ($procs | ForEach-Object { "{0}={1}MB" -f $_.ProcessName, [math]::Round($_.WorkingSet64 / 1MB, 1) }) -join ', '
}
