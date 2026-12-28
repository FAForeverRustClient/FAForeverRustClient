// Run from the repository root. See gpui-client/BENCHMARKS.md.
import { spawnSync } from 'node:child_process'
import { readFileSync, writeFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'

const args = process.argv.slice(2)
for (const arg of args) {
  if (!/^--(tour|release|(out|compare|from-log)=.+)$/.test(arg)) {
    throw new Error('Expected --release, --tour, --out=FILE, --compare=FILE or --from-log=FILE')
  }
}
const log = args.find(arg => arg.startsWith('--from-log='))?.slice(11)
if (log) {
  if (args.length !== 1) throw new Error('Use --from-log alone')
  // Keep the rest of the log, including any personal data, out of the report.
  const groups = new Map()
  for (const line of readFileSync(log, 'utf8').split(/\r?\n/)) {
    if (!line.includes('faf_gpui::tabs: navigation to ')) continue
    const tab = /\btab="?(chat|play|maps|replays|leaderboard|news)"?(?:\s|$)/.exec(line)?.[1]
    const timing = /\b(drawn|results)_us=(\d+)\b/.exec(line)
    if (!tab || !timing) continue
    const stage = timing[1] === 'drawn'
      ? (line.includes('revisit=true') ? 'revisit draw' : 'first draw')
      : (line.includes('cached=true') ? 'cached results' : 'ready results')
    const key = tab + '/' + stage
    if (!groups.has(key)) groups.set(key, [])
    groups.get(key).push(Number(timing[2]))
  }
  if (!groups.size) throw new Error('No navigation timings found. Enable FAF_LOG=faf_gpui::tabs=debug')
  const report = {}
  for (const [key, times] of groups) {
    const n = times.length
    const first = times[0]
    times.sort((a, b) => a - b)
    const median = (times[Math.floor((n - 1) / 2)] + times[Math.floor(n / 2)]) / 2
    report[key] = { n, first, median, p95: times[Math.ceil(n * 0.95) - 1], max: times.at(-1) }
  }
  console.log('Recorded navigation, microseconds')
  console.table(report)
  process.exit(0)
}
const release = args.includes('--release')
const tour = args.includes('--tour')
const cwd = fileURLToPath(new URL('../gpui-client/', import.meta.url))
const output = args.find(arg => arg.startsWith('--out='))?.slice(6)
const compare = args.find(arg => arg.startsWith('--compare='))?.slice(10)
const mode = [process.platform, process.arch, release ? 'release' : 'test', tour ? 'tour' : 'search'].join('/')
const baseline = compare && JSON.parse(readFileSync(compare, 'utf8'))
if (baseline && (baseline.schema !== 1 || baseline.mode !== mode)) {
  throw new Error('Use a baseline with the same benchmark version, platform, profile and tour option')
}
if (tour && process.platform !== 'win32') throw new Error('The desktop tour needs Windows')

function run(name) {
  const cmd = ['test', '--locked', '-j', '3', '--bin', 'faf-gpui']
  if (release) cmd.push('--release')
  const result = spawnSync('cargo', [...cmd, name, '--', '--ignored', '--nocapture', '--color', 'never'], {
    cwd, encoding: 'utf8', stdio: ['ignore', 'pipe', 'inherit'], maxBuffer: 8 * 1024 * 1024,
    timeout: 30 * 60 * 1000,
  })
  if (result.error) throw result.error
  if (result.status !== 0 || !result.stdout.includes('test result: ok. 1 passed')) {
    throw new Error(name + ' failed or did not run exactly once. Run the named Cargo test for details.')
  }
  return result.stdout.split(/\r?\n/)
}

const samples = {}
const resources = []
function record(key, index, value) {
  const series = samples[key] ??= []
  if (series.length !== Number(index)) throw new Error('Unexpected sample order for ' + key)
  series.push(Number(value))
}
for (const line of run('benchmark_local_replay_search')) {
  const match = /^search (\w+) (\d+) (\d+)$/.exec(line)
  if (match) record('search/' + match[1], match[2], match[3])
}
if (tour) {
  for (const line of run('offline_tab_tour')) {
    const sample = /^sample (\w+) (\d+) (\d+) (\d+) (\d+)$/.exec(line)
    if (sample) {
      const [, tab, index, active, render, draw] = sample
      record('activation/' + tab, index, active)
      record('render_start/' + tab, index, render)
      record('draw/' + tab, index, draw)
    }
    const memory = /^resources (\d+) (\d+) (\d+)$/.exec(line)
    if (memory) {
      const [, round, cpuTicks, bytes] = memory.map(Number)
      resources.push({ round, cpuTicks, bytes })
    }
  }
}
function stats(series) {
  if (series?.length !== 31) throw new Error('Expected first visit and 30 repeats')
  const [first, ...sorted] = series
  sorted.sort((a, b) => a - b)
  return { first, median: (sorted[14] + sorted[15]) / 2, p95: sorted[28], max: sorted[29] }
}
if (Object.keys(samples).length !== (tour ? 23 : 5)) throw new Error('Incomplete benchmark')
const rows = {}
for (const [key, values] of Object.entries(samples)) {
  const current = stats(values)
  rows[key] = current
  if (baseline) {
    const old = stats(baseline.samples[key])
    for (const field of ['first', 'median', 'p95']) current[field + 'Delta'] = current[field] - old[field]
  }
}
console.log(mode, 'microseconds, deltas are current minus baseline')
console.table(rows)
if (resources.length === 32) {
  const start = resources[0]
  console.table(resources.filter(r => [0, 1, 11, 21, 31].includes(r.round)).map(r => ({
    rounds: r.round,
    workingSetMiB: Math.round(r.bytes / 1048576),
    cpuMs: Math.round((r.cpuTicks - start.cpuTicks) / 10000),
  })))
} else if (tour) {
  console.warn('Process samples unavailable or incomplete')
}
if (output) writeFileSync(output, JSON.stringify({ schema: 1, mode, samples, resources }, null, 2) + '\n', { flag: 'wx' })
