// Guardião de um terminal interativo: um processo pequeno e separado do servidor que segura o pty do Claude Code e a
// tela dele. O servidor conversa com ele por um socket Unix em <pasta>/<pid>.sock (pasta 700, socket 600: só o seu
// usuário). Se o servidor cai ou reinicia, o guardião continua, com o Claude e a tela; o servidor novo acha o socket,
// reconecta e recebe a tela inteira (pty/guardado.ts). Encerrar a sessão (botão Encerrar, o Claude sair) encerra
// também o guardião.
//
//   node guardiao.js iniciar <spec.json>   o servidor chama (e espera): abre o guardião desligado do servidor e
//                                          devolve, na saída, o PID do Claude Code
//   node guardiao.js rodar <spec.json>     o guardião em si (lê e apaga o spec, que pode ter o ambiente)
//
// Mensagens, uma por linha, em JSON. Guardião -> servidor: {t:'ola', pid, info, cols, rows}, {t:'tela', d} (a tela
// montada, com os modos e a rolagem, logo ao conectar), {t:'d', d} (saída), {t:'fim', code}. Servidor -> guardião:
// {t:'info', info} (o PtyInfo do servidor, para reconectar com o mesmo id), {t:'w', d}, {t:'r', c, r}, {t:'k'}
// (encerrar), {t:'ok'} (viu o fim: o guardião sai).
import { spawn } from 'node:child_process';
import { chmodSync, mkdirSync, openSync, readFileSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { createServer, type Socket } from 'node:net';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { loadHeadlessScreen } from './screen';
import type { PtyProcess, PtyScreen } from './manager';
import { registroDe, socketDe, type RegistroGuardiao, type SpecGuardiao } from './guardiao-comum';
import type { PtyInfo } from '../../shared/types';

/** Depois que o Claude sai: quanto esperar o servidor ver o fim antes de sair mesmo assim. */
const ESPERA_FIM_MS = 120_000;


function gravarRegistro(dir: string, r: RegistroGuardiao): void {
  const final = registroDe(dir, r.pid);
  const tmp = `${final}.tmp`;
  writeFileSync(tmp, JSON.stringify(r), { mode: 0o600 });
  renameSync(tmp, final);
}

/** Abre o guardião desligado do servidor e imprime o PID do Claude quando ele estiver pronto para conexões. */
async function iniciar(specPath: string): Promise<void> {
  const spec = JSON.parse(readFileSync(specPath, 'utf8')) as SpecGuardiao;
  mkdirSync(spec.dir, { recursive: true, mode: 0o700 });
  const log = openSync(join(spec.dir, 'guardiao.log'), 'a', 0o600);
  const filho = spawn(process.execPath, [...process.execArgv, fileURLToPath(import.meta.url), 'rodar', specPath], {
    detached: true,
    stdio: ['ignore', 'pipe', log],
  });
  const pid = await new Promise<string>((ok, falha) => {
    let saida = '';
    const tempo = setTimeout(() => falha(new Error('o guardião não respondeu')), 15_000);
    filho.stdout!.on('data', (c: Buffer) => {
      saida += c.toString();
      const linha = saida.split('\n')[0];
      if (saida.includes('\n')) {
        clearTimeout(tempo);
        ok(linha.trim());
      }
    });
    filho.on('exit', (code) => {
      clearTimeout(tempo);
      falha(new Error(`o guardião saiu (código ${code})`));
    });
  });
  filho.stdout!.destroy();
  filho.unref();
  process.stdout.write(`${pid}\n`);
  process.exit(0);
}

/** O guardião: abre o Claude Code no pty, guarda a tela e atende um servidor por vez. */
async function rodar(specPath: string): Promise<void> {
  const spec = JSON.parse(readFileSync(specPath, 'utf8')) as SpecGuardiao;
  rmSync(specPath, { force: true });
  const nodePty = (await import('node-pty')) as unknown as {
    spawn?: (f: string, a: string[], o: Record<string, unknown>) => PtyProcess;
    default?: { spawn: (f: string, a: string[], o: Record<string, unknown>) => PtyProcess };
  };
  const abrir = nodePty.spawn ?? nodePty.default?.spawn;
  if (!abrir) throw new Error('node-pty sem spawn()');
  const telaCriar = (await loadHeadlessScreen()).create;
  const tela: PtyScreen | null = telaCriar ? telaCriar(spec.cols, spec.rows) : null;
  // sem a tela completa: guarda a saída bruta (o fim dela)
  let bruta = '';

  const proc = abrir(spec.file, spec.args, { name: 'xterm-256color', cwd: spec.cwd, cols: spec.cols, rows: spec.rows, env: spec.env });
  const registro: RegistroGuardiao = { pid: proc.pid, guardiao: process.pid, info: null, cols: spec.cols, rows: spec.rows };
  const sock = socketDe(spec.dir, proc.pid);
  rmSync(sock, { force: true });

  let cliente: Socket | null = null;
  /** Cliente conectando: a saída nova espera a tela montada ser mandada. */
  let fila: string[] | null = null;
  let terminou = false;
  let saindo: ReturnType<typeof setTimeout> | null = null;

  const mandar = (s: Socket | null, msg: unknown) => {
    if (s && !s.destroyed) s.write(JSON.stringify(msg) + '\n');
  };
  const sair = () => {
    try {
      servidor.close();
    } catch {
      /* já fechado */
    }
    rmSync(sock, { force: true });
    rmSync(registroDe(spec.dir, proc.pid), { force: true });
    process.exit(0);
  };

  proc.onData((d) => {
    if (tela) tela.write(d);
    else bruta = (bruta + d).slice(-512 * 1024);
    if (fila) fila.push(d);
    else mandar(cliente, { t: 'd', d });
  });
  proc.onExit(({ exitCode }) => {
    terminou = true;
    registro.exitCode = exitCode;
    gravarRegistro(spec.dir, registro);
    if (cliente && !fila) mandar(cliente, { t: 'fim', code: exitCode });
    saindo = setTimeout(sair, ESPERA_FIM_MS);
  });

  const atender = (s: Socket) => {
    if (cliente && cliente !== s) cliente.destroy();
    cliente = s;
    fila = [];
    const pronto = () => {
      if (cliente !== s) return;
      mandar(s, { t: 'ola', pid: proc.pid, info: registro.info, cols: registro.cols, rows: registro.rows });
      mandar(s, { t: 'tela', d: tela ? tela.serialize() : bruta });
      for (const d of fila ?? []) mandar(s, { t: 'd', d });
      fila = null;
      if (terminou) mandar(s, { t: 'fim', code: registro.exitCode ?? 0 });
    };
    if (tela) tela.write('', pronto);
    else pronto();
    let resto = '';
    s.setEncoding('utf8');
    s.on('data', (c: string) => {
      resto += c;
      let i: number;
      while ((i = resto.indexOf('\n')) >= 0) {
        const linha = resto.slice(0, i);
        resto = resto.slice(i + 1);
        let m: { t?: string; d?: unknown; c?: unknown; r?: unknown; info?: PtyInfo };
        try {
          m = JSON.parse(linha);
        } catch {
          continue;
        }
        if (m.t === 'w' && typeof m.d === 'string' && !terminou) proc.write(m.d);
        else if (m.t === 'r' && typeof m.c === 'number' && typeof m.r === 'number' && !terminou) {
          proc.resize(m.c, m.r);
          tela?.resize(m.c, m.r);
          registro.cols = m.c;
          registro.rows = m.r;
        } else if (m.t === 'k' && !terminou) proc.kill();
        else if (m.t === 'info' && m.info) {
          registro.info = m.info;
          gravarRegistro(spec.dir, registro);
        } else if (m.t === 'ok' && terminou) {
          if (saindo) clearTimeout(saindo);
          sair();
        }
      }
    });
    const largou = () => {
      if (cliente === s) {
        cliente = null;
        fila = null;
      }
    };
    s.on('close', largou);
    s.on('error', largou);
  };

  const servidor = createServer(atender);
  await new Promise<void>((ok) => servidor.listen(sock, ok));
  chmodSync(sock, 0o600);
  gravarRegistro(spec.dir, registro);
  // pronto para conexões: o "iniciar" devolve o PID ao servidor
  process.stdout.write(`${proc.pid}\n`);
  process.on('SIGTERM', () => {
    if (!terminou) proc.kill();
  });
}

const [modo, arquivo] = process.argv.slice(2);
if (modo === 'iniciar' && arquivo) {
  iniciar(arquivo).catch((err: unknown) => {
    process.stderr.write(`${err instanceof Error ? err.message : String(err)}\n`);
    process.exit(1);
  });
} else if (modo === 'rodar' && arquivo) {
  rodar(arquivo).catch((err: unknown) => {
    process.stderr.write(`[guardião] ${err instanceof Error ? err.stack : String(err)}\n`);
    process.exit(1);
  });
}
