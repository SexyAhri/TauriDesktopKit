import assert from "node:assert/strict"
import { ps, until } from "./windows.mjs"

// Read only counters for the process we launched and its descendants. A working
// set may include shared pages multiple times. Track private bytes separately.
export function processTree(pid) {
  assert(Number.isSafeInteger(pid) && pid > 0)
  const data = ps(`
    $tree = Get-CimInstance Win32_Process -Property ProcessId,ParentProcessId
    $ids = New-Object 'System.Collections.Generic.HashSet[int]'
    [void]$ids.Add(${pid})
    do {
      $count = $ids.Count
      foreach ($row in $tree) {
        if ($ids.Contains($row.ParentProcessId)) { [void]$ids.Add($row.ProcessId) }
      }
    } while ($ids.Count -gt $count)
    $data = foreach ($proc in Get-Process -Id ([int[]]$ids) -ErrorAction SilentlyContinue) {
      if (!$proc.HasExited) {
        try {
          [pscustomobject]@{
            pid = $proc.Id
            born = $proc.StartTime.ToFileTimeUtc().ToString()
            private = $proc.PrivateMemorySize64
            working = $proc.WorkingSet64
            handles = $proc.HandleCount
            threads = $proc.Threads.Count
            cpu = $proc.TotalProcessorTime.TotalMilliseconds
          }
        } catch { if (!$proc.HasExited) { throw } }
      }
    }
    ConvertTo-Json -InputObject @($data) -Compress`)
  const processes = JSON.parse(data)
  const host = processes.find(entry => entry.pid === pid)
  assert(host && processes.length > 1, "Expected the host and its WebView2 processes")
  const total = { count: processes.length }
  for (const key of ["private", "working", "handles", "threads", "cpu"]) {
    total[key] = processes.reduce((sum, item) => sum + item[key], 0)
  }
  return { host, total, processes }
}

export async function waitForExit(processes) {
  const rows = Array.from(processes, p => {
    assert(Number.isSafeInteger(p.pid) && p.pid > 0)
    assert.match(p.born, /^\d+$/)
    return p.pid + "='" + p.born + "'"
  })
  // Check creation times too, since Windows may already have recycled a PID.
  await until("WebView2 process cleanup", () => !ps(`
    $started = @{ ${rows.join(";")} }
    foreach ($proc in Get-Process -Id ([int[]]$started.Keys) -ErrorAction SilentlyContinue) {
      if (!$proc.HasExited -and $proc.StartTime.ToFileTimeUtc().ToString() -eq $started[$proc.Id]) { $proc.Id }
    }
    exit 0`), 20000)
}

export function idleCpu(first, last) {
  const times = new Map(first.processes.map(p => [p.born + ":" + p.pid, p.cpu]))
  let elapsed = 0, shared = 0
  for (const p of last.processes) {
    const then = times.get(p.born + ":" + p.pid)
    if (then == null) continue
    elapsed += p.cpu - then
    shared++
  }
  return { shared, ms: elapsed, percentOfOneCore: 100 * elapsed / (last.at - first.at) }
}
