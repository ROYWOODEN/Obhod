import { spawn } from 'node:child_process'
import { createServer } from 'node:net'
import process from 'node:process'
import { fileURLToPath } from 'node:url'

const host = '127.0.0.1'
const preferredPort = 1420

function findPort(port) {
  return new Promise((resolve, reject) => {
    const server = createServer()
    server.once('error', reject)
    server.listen({ host, port, exclusive: true }, () => {
      const { port: available } = server.address()
      server.close((error) => (error ? reject(error) : resolve(available)))
    })
  })
}

const port = await findPort(preferredPort).catch((error) => {
  if (error.code === 'EADDRINUSE' || error.code === 'EACCES') return findPort(0)
  throw error
})

if (port !== preferredPort) console.info(`Obhod: port ${preferredPort} unavailable, using ${port}.`)

const cli = fileURLToPath(new URL('../node_modules/@tauri-apps/cli/tauri.js', import.meta.url))
const config = JSON.stringify({ build: { devUrl: `http://${host}:${port}` } })
const child = spawn(process.execPath, [cli, 'dev', '--config', config, ...process.argv.slice(2)], {
  env: { ...process.env, OBHOD_DEV_PORT: String(port) },
  stdio: 'inherit',
})

child.once('error', (error) => {
  console.error(error)
  process.exitCode = 1
})
child.once('exit', (code, signal) => {
  process.exitCode = code ?? (signal === 'SIGINT' ? 130 : 1)
})
