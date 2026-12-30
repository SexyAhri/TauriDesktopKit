import assert from "node:assert/strict"
import { ps, until } from "./windows.mjs"

// Read only counters for the process we launched and its descendants. A working
// set may include shared pages multiple times. Track private bytes separately.
export function processTree(pid) {
  assert(Number.isSafeInteger(pid) && pid > 0)
  const data = ps(`
    # A process can outlive its parent, whose PID may then be assigned to our
    # test application. Validate creation order on every edge of the tree.
    $tree = Get-CimInstance Win32_Process -Property ProcessId,ParentProcessId,CreationDate
    $root = $tree | Where-Object ProcessId -eq ${pid}
    if (!$root.CreationDate) { throw 'Host exited before sampling' }
    $born = @{ [int]${pid} = $root.CreationDate }
    do {
      $count = $born.Count
      foreach ($row in $tree) {
        $parent = $born[[int]$row.ParentProcessId]
        if ($parent -and $row.CreationDate -ge $parent) {
          $born[[int]$row.ProcessId] = $row.CreationDate
        }
      }
    } while ($born.Count -gt $count)
    # Only classify the processes in this run. Never save command lines.
    $roles = @{ [int]${pid} = 'host' }
    $filter = ($born.Keys | ForEach-Object { "ProcessId = $_" }) -join " OR "
    foreach ($row in Get-CimInstance Win32_Process -Filter $filter -Property ProcessId,CreationDate,Name,CommandLine) {
      $id = [int]$row.ProcessId
      if ($born[$id] -ne $row.CreationDate -or $row.Name -ne 'msedgewebview2.exe') { continue }
      $roles[$id] = if ($row.CommandLine -match ' --type=(gpu-process|renderer|utility|crashpad-handler)\\b') {
        $Matches[1]
      } else { 'browser' }
    }
    $data = foreach ($proc in Get-Process -Id ([int[]]$born.Keys) -ErrorAction SilentlyContinue) {
      try {
        if (!$proc.HasExited -and [Math]::Abs(($proc.StartTime - $born[$proc.Id]).TotalMilliseconds) -lt 1) {
          [pscustomobject]@{
            pid = $proc.Id
            role = $roles[$proc.Id]
            born = $proc.StartTime.ToFileTimeUtc().ToString()
            private = $proc.PrivateMemorySize64
            working = $proc.WorkingSet64
            handles = $proc.HandleCount
            threads = $proc.Threads.Count
            cpu = $proc.TotalProcessorTime.TotalMilliseconds
          }
        }
      } catch { if (!$proc.HasExited) { throw } }
    }
    ConvertTo-Json -InputObject @($data) -Compress`)
  const processes = JSON.parse(data)
  const host = processes.find(entry => entry.pid === pid)
  assert(host && processes.length > 1, "Expected the host and its WebView2 processes")
  assert(processes.every(p => BigInt(p.born) >= BigInt(host.born)), "A stale PID contaminated the sample")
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
