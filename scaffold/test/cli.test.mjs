import assert from 'node:assert/strict'
import { execFileSync, spawnSync } from 'node:child_process'
import {
  existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, renameSync, rmSync, writeFileSync,
} from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, isAbsolute, join, relative, resolve } from 'node:path'
import test from 'node:test'

const root = resolve(import.meta.dirname, '../..')
const cli = join(root, 'scaffold/cli.mjs')
const git = 'https://example.invalid/desktop-kit.git'
const rev = '0123456789abcdef0123456789abcdef01234567'
const read = (dir, file) => readFileSync(join(dir, file), 'utf8')
const json = (dir, file) => JSON.parse(read(dir, file))

function workspace(t) {
  const base = resolve(tmpdir())
  const cwd = mkdtempSync(join(base, 'kit-cli-'))
  t.after(() => {
    assert.equal(dirname(cwd), base)
    rmSync(cwd, { recursive: true, force: true })
  })
  return cwd
}

function runWithInput(cwd, input, ...args) {
  const result = spawnSync(process.execPath, [cli, ...args], {
    cwd, input, encoding: 'utf8', timeout: 15_000, windowsHide: true,
  })
  if (result.error) throw result.error
  assert.equal(result.signal, null)
  return result
}

function run(cwd, ...args) {
  return runWithInput(cwd, '', ...args)
}

test('wizard consumes each response once, keeps flags and cancels on EOF', t => {
  const cwd = workspace(t)
  assert.notEqual(runWithInput(cwd, 'Interrupted\n', '--interactive').status, 0)
  assert.deepEqual(readdirSync(cwd), [])
  const input = ['CodeHouse', '', '便签 & 草稿', 'widget', 'native', '1444',
    'window-state,sqlite,sqlite', 'git', git, rev].join('\n') + '\n'
  const result = runWithInput(cwd, input, '-i', '--identifier', 'dev.example.house')
  assert.equal(result.status, 0, result.stderr)
  const app = join(cwd, 'CodeHouse')
  assert.equal(json(app, 'package.json').name, 'code-house')
  const config = json(app, 'src-tauri/tauri.conf.json')
  assert.equal(config.identifier, 'dev.example.house')
  assert.equal(config.productName, '便签 & 草稿')
  assert.equal(config.app.windows[0].decorations, true)
  assert.match(read(app, 'index.html'), /便签 &amp; 草稿/)
  assert.ok(dependency(app).includes(rev))
  assert.equal(dependency(app).match(/"sqlite"/g).length, 1)
  assert.ok(read(app, 'src-tauri/src/main.rs').includes('restore_and_track'))
})

function create(cwd, dir, ...options) {
  const result = run(cwd, dir, '--yes', ...options)
  assert.equal(result.status, 0, result.stderr || result.stdout)
  return join(cwd, dir)
}

function dependency(app) {
  const cargo = read(app, 'src-tauri/Cargo.toml')
  const line = cargo.match(/^tauri-desktop-kit\s*=\s*\{([^}]+)\}/m)
  assert.ok(line, cargo)
  return line[1]
}

function checkPackages(app, source = join(app, 'vendor')) {
  const { dependencies } = json(app, 'package.json')
  for (const name of ['i18n', 'react-ui', 'react-shell', 'react-window', 'theme']) {
    const key = '@tauri-desktop-kit/' + name
    const spec = dependencies[key]
    assert.match(spec, /^file:/)
    if (source !== root) assert.ok(!isAbsolute(spec.slice(5)))
    const pkg = resolve(app, spec.slice(5))
    assert.equal(pkg, join(source, 'packages', name))
    assert.equal(json(pkg, 'package.json').name, key)
    assert.ok(existsSync(join(pkg, 'src/index.ts')))
  }
}

test('help, version and unattended invocation never write a project', t => {
  const cwd = workspace(t)
  const help = run(cwd, '--help')
  assert.equal(help.status, 0)
  assert.match(help.stdout, /--template/)
  assert.match(help.stdout, /--vendor-only/)
  assert.match(help.stdout, /--git/)
  const version = run(cwd, '--version')
  assert.equal(version.status, 0)
  assert.ok(version.stdout.includes(json(root, 'package.json').version))
  run(cwd)
  assert.deepEqual(readdirSync(cwd), [])
})

test('standalone export matches every vendored application file and its source version', t => {
  const cwd = workspace(t)
  const directory = join(cwd, '底座 源码')
  mkdirSync(directory)
  const result = run(cwd, directory, '--vendor-only')
  assert.equal(result.status, 0, result.stderr)
  assert.match(result.stdout, /versions\.json/)
  assert.doesNotMatch(result.stdout, /npm install/)
  assert.deepEqual(readdirSync(directory), ['vendor'])
  const standalone = join(directory, 'vendor')
  const bundled = join(create(cwd, 'my-app'), 'vendor')
  const files = dir => readdirSync(dir, { recursive: true, withFileTypes: true })
    .filter(entry => entry.isFile())
    .map(entry => relative(dir, join(entry.parentPath, entry.name))).sort()
  const paths = files(standalone)
  assert.deepEqual(paths, files(bundled))
  for (const file of paths) {
    assert.deepEqual(readFileSync(join(standalone, file)), readFileSync(join(bundled, file)), file)
  }
  const npm = {}
  for (const pkg of ['i18n', 'react-shell', 'react-ui', 'react-window', 'theme']) {
    const info = json(root, 'packages/' + pkg + '/package.json')
    npm[info.name] = info.version
  }
  assert.deepEqual(json(standalone, 'versions.json'), {
    generator: json(root, 'package.json').version,
    rust: { 'tauri-desktop-kit': read(root, 'Cargo.toml').match(/^version = "(.*)"/m)[1] },
    npm,
  })
  assert.ok(existsSync(join(standalone, 'tauri-desktop-kit/src/updater/test-signature.json')))
  const fresh = create(cwd, 'kit', '--vendor-only')
  assert.deepEqual(readdirSync(fresh), ['vendor'])
  assert.notEqual(run(cwd, fresh, '--vendor-only', '--yes').status, 0)
})

test('MIT terms follow independently copied components without licensing the host app', t => {
  const app = create(workspace(t), 'license-check')
  const license = read(root, 'LICENSE').replaceAll('\r\n', '\n')
  assert.match(license, /^MIT License\n/)
  assert.equal(json(root, 'package.json').license, 'MIT')
  assert.equal(read(app, 'vendor/LICENSE'), license)
  assert.equal(read(app, 'vendor/tauri-desktop-kit/LICENSE'), license)
  assert.match(read(app, 'vendor/tauri-desktop-kit/Cargo.toml'), /^license = "MIT"$/m)
  for (const pkg of readdirSync(join(app, 'vendor/packages'))) {
    assert.equal(read(app, 'vendor/packages/' + pkg + '/LICENSE'), license)
    assert.equal(json(app, 'vendor/packages/' + pkg + '/package.json').license, 'MIT')
  }
  assert.ok(!existsSync(join(app, 'LICENSE')))
  assert.equal(json(app, 'package.json').license, undefined)
  assert.doesNotMatch(read(app, 'src-tauri/Cargo.toml'), /^license\s*=/m)
})

test('standalone export rejects application settings and keeps existing contents intact', t => {
  const cwd = workspace(t)
  assert.notEqual(run(cwd, '--vendor-only').status, 0)
  for (const args of [
    ['--interactive'], ['--name', 'my-app'], ['--template', 'desktop'], ['--features', 'sqlite'],
    ['--kit', root], ['--git', git, '--rev', rev], ['--registry-version', '1.2.3'],
  ]) {
    const result = run(cwd, 'export', '--vendor-only', ...args)
    assert.notEqual(result.status, 0, args.join(' '))
    assert.match(result.stderr, /--vendor-only/)
    assert.deepEqual(readdirSync(cwd), [])
  }
  writeFileSync(join(cwd, 'local.txt'), 'existing')
  assert.notEqual(run(cwd, '.', '--vendor-only', '--yes').status, 0)
  assert.deepEqual(readdirSync(cwd), ['local.txt'])
  assert.equal(read(cwd, 'local.txt'), 'existing')
})

test('generated ignore rules preserve source files and locks but exclude local outputs', t => {
  const cwd = create(workspace(t), 'ignore-check')
  const ignored = [
    'dist/assets/app.js', 'node_modules/vite/index.js', 'src-tauri/target/release/app.exe',
    'src-tauri/gen/schemas/desktop.json', '.env', '.env.local', 'src-tauri/secret.key',
    'desktop.pfx', '.vite/cache', 'app.tsbuildinfo', 'archive.tgz',
  ]
  const tracked = [
    '.env.example', 'package-lock.json', 'src-tauri/Cargo.lock', 'vendor/versions.json',
    'vendor/tauri-desktop-kit/src/lib.rs', 'src-tauri/icons/icon.ico',
  ]
  const options = { cwd, encoding: 'utf8', windowsHide: true }
  execFileSync('git', ['init', '--quiet'], options)
  const output = execFileSync('git', ['-c', 'core.excludesFile=', 'check-ignore', '--stdin'], {
    ...options, input: [...ignored, ...tracked].join('\n') + '\n',
  })
  assert.deepEqual(output.trim().split(/\r?\n/), ignored)
})

test('default project can move without a sibling kit checkout', t => {
  const cwd = workspace(t)
  mkdirSync(join(cwd, 'notes'))
  const original = create(cwd, 'notes')
  const app = join(cwd, '移动后 notes')
  renameSync(original, app)
  checkPackages(app)
  const path = dependency(app).match(/\bpath\s*=\s*"([^"]+)"/)?.[1]
  assert.ok(path && !isAbsolute(path))
  const kit = resolve(app, 'src-tauri', path)
  assert.equal(kit, join(app, 'vendor/tauri-desktop-kit'))
  assert.doesNotMatch(read(kit, 'Cargo.toml'), /examples\/control-center/)
  assert.match(read(app, 'README.md'), /npm run desktop/)
  assert.match(json(app, 'package.json').scripts.package, /tauri build/)
  for (const file of ['build.rs', 'src/lib.rs']) assert.ok(existsSync(join(kit, file)), file)
  for (const dir of ['node_modules', 'dist', 'src-tauri/target', 'vendor/tauri-desktop-kit/target']) {
    assert.ok(!existsSync(join(app, dir)), dir)
  }
})

for (const template of ['desktop', 'tray', 'widget']) {
  test(template + ' selects only the requested features, commands and controls', t => {
    const custom = template !== 'tray'
    const tray = template !== 'desktop'
    const widget = template === 'widget'
    const app = create(workspace(t), 'test-app', '--template', template,
      '--name', 'daily-notes', '--identifier', 'dev.example.notes', '--title', '测试便签',
      '--window', custom ? 'custom' : 'native', '--port', '1425',
      ...(widget ? ['--features', 'sqlite,window-state'] : []))
    assert.equal(json(app, 'package.json').name, 'daily-notes')
    const config = json(app, 'src-tauri/tauri.conf.json')
    assert.equal(config.identifier, 'dev.example.notes')
    assert.equal(config.productName, '测试便签')
    assert.equal(new URL(config.build.devUrl).port, '1425')
    assert.match(read(app, 'vite.config.ts'), /port:\s*1425\b/)
    const main = config.app.windows.find(window => window.label === 'main')
    assert.equal(main.decorations ?? true, !custom)
    const { capabilities } = config.app.security
    assert.equal(capabilities.length, widget ? 2 : 1)
    if (widget) {
      assert.deepEqual(capabilities[1].windows, ['clock'])
      assert.deepEqual(capabilities[1].permissions, ['clock-language'])
      assert.match(read(app, 'src-tauri/permissions/clock-language.toml'), /commands.allow = \["clock_language"\]/)
    }
    assert.deepEqual(capabilities[0].windows, ['main'])
    const { permissions } = capabilities[0]
    assert.ok(permissions.includes('note-actions'))
    assert.equal(permissions.includes('core:window:allow-start-dragging'), custom)
    if (!custom) assert.deepEqual(permissions, ['note-actions'])
    const icon = config.bundle.icon.find(file => file.endsWith('.ico'))
    const bytes = readFileSync(join(app, 'src-tauri', icon))
    assert.equal(bytes.readUInt16LE(2), 1)
    assert.ok(bytes.readUInt16LE(4) > 1)
    assert.match(read(app, 'public/mark.svg'), /<svg /)

    const kit = dependency(app)
    assert.equal(kit.includes('"tray"'), tray)
    assert.equal(kit.includes('"single-instance"'), tray)
    assert.equal(kit.includes('"overlay"'), widget)
    assert.equal(kit.includes('"sqlite"'), widget)
    assert.equal(kit.includes('"window-state"'), widget)
    assert.doesNotMatch(kit, /"capture"|"autostart"/)
    const rust = read(app, 'src-tauri/src/main.rs')
    const ui = read(app, 'src/main.tsx')
    const acl = read(app, 'src-tauri/permissions/note-actions.toml')
    assert.equal(rust.includes('hide_on_close'), tray)
    assert.equal(existsSync(join(app, 'src-tauri/src/clock.rs')), widget)
    for (const code of [rust, ui, acl]) {
      assert.doesNotMatch(code, /\/\/\s*#(?:if|else|endif)\b/)
      assert.match(code, /load_note/)
      assert.match(code, /save_note/)
      assert.equal(code.includes('close_window'), custom)
      assert.match(code, /confirm_exit/)
      assert.equal(code.includes('reveal_editor'), tray)
      assert.equal(code.includes('clock_enabled'), widget)
      assert.equal(code.includes('set_clock'), widget)
    }
    assert.match(rust, /api\.prevent_close\(\)/)
    assert.match(rust, /exits\.bind\(requests\)/)
    if (tray) assert.match(rust, /"quit" => request_exit\(app\)/)
    assert.doesNotMatch(ui, /window\.confirm/)
  })
}

test('the first Git release can use the new editor exit protocol without new Rust APIs', t => {
  const app = create(workspace(t), 'previous', '--git', git, '--tag', 'v1.1.0')
  assert.match(read(app, 'src-tauri/src/main.rs'), /mod exit;/)
  assert.equal(read(app, 'src-tauri/src/exit.rs'), read(root, 'src/window/exit.rs').replaceAll('\r\n', '\n'))
  assert.match(read(app, 'src-tauri/src/exit.LICENSE'), /MIT License/)
})

test('explicit Rust sources omit the vendored crate and retain UI packages', t => {
  const cwd = workspace(t)
  for (const [name, flags, expected] of [
    ['revision', ['--git', git, '--rev', rev], /rev\s*=\s*"0123456789abcdef0123456789abcdef01234567"/],
    ['tagged', ['--git', git, '--tag', 'v1.2.3'], /tag\s*=\s*"v1\.2\.3"/],
    ['registry', ['--registry-version', '1.2.3'], /version\s*=\s*"=1\.2\.3"/],
  ]) {
    const app = create(cwd, name, ...flags)
    const kit = dependency(app)
    assert.match(kit, expected)
    assert.equal(kit.includes(git), name !== 'registry')
    assert.doesNotMatch(kit, /\bpath\s*=/)
    assert.ok(!existsSync(join(app, 'vendor/tauri-desktop-kit')))
    assert.deepEqual(json(app, 'vendor/versions.json').rust, {})
    checkPackages(app)
  }
})

test('local development mode points to the requested kit', t => {
  const app = create(workspace(t), 'local-notes', '--kit', root)
  assert.ok(!existsSync(join(app, 'vendor')))
  const path = dependency(app).match(/\bpath\s*=\s*"([^"]+)"/)?.[1]
  assert.ok(path)
  assert.equal(resolve(app, 'src-tauri', path), root)
  checkPackages(app, root)
})

test('invalid arguments fail before creating any project files', t => {
  const cwd = workspace(t)
  for (const args of [
    ['--unknown'], ['--template', 'web'], ['--window', 'web'], ['--name', '../escape'],
    ['--name', 'tauri'], ['--title', 'broken/path'],
    ['--identifier', 'dev..bad id'], ['--port', '0'], ['--port', '65536'], ['--port', '1425x'],
    ['--features', 'sqlite,missing'], ['--kit', 'missing'], ['--registry-version', 'latest'],
    ['--git', git], ['--rev', rev], ['--git', git, '--rev', 'main'],
    ['--git', git, '--tag', 'bad..tag'], ['--git', git + '?query=1', '--rev', rev],
    ['--git', 'https://foo:bar@example.invalid/repo', '--rev', rev],
    ['--git', 'https:example.invalid/repo', '--rev', rev],
    ['--git', git, '--rev', rev, '--tag', 'v1.2.3'], ['--kit', root, '--registry-version', '1.2.3'],
  ]) {
    const result = run(cwd, 'blocked', '--yes', ...args)
    assert.notEqual(result.status, 0, args.join(' '))
    assert.ok((result.stderr + result.stdout).trim(), args.join(' '))
    assert.deepEqual(readdirSync(cwd), [], args.join(' '))
  }
})

test('nonempty directories and existing files are preserved even with --yes', t => {
  const cwd = workspace(t)
  const dir = join(cwd, 'existing')
  mkdirSync(dir)
  writeFileSync(join(dir, 'package.json'), 'keep me')
  writeFileSync(join(cwd, 'file'), 'keep me too')
  for (const target of ['existing', 'file']) assert.notEqual(run(cwd, target, '--yes').status, 0)
  assert.deepEqual(readdirSync(dir), ['package.json'])
  assert.equal(read(dir, 'package.json'), 'keep me')
  assert.equal(read(cwd, 'file'), 'keep me too')
})
