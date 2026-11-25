// Terminais guardados (ver pty/guardiao.ts): o servidor abre cada sessão por um guardião e conversa com ele pelo
// socket. O PtyManager não muda: recebe daqui um SpawnPty (que devolve um PtyProcess falando com o guardião) e, ao
// subir, a lista dos guardiões que já estavam rodando (adotar), que viram terminais de novo, com a mesma tela.
import { spawnSync } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import { chmodSync, mkdirSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { connect, type Socket } from 'node:net';
import { dirname, join } from 'node:path';
import type { PtyInfo } from '../../shared/types';
import type { PtyProcess, SpawnPty } from './manager';
import { registroDe, socketDe, type SpecGuardiao } from './guardiao-comum';

interface Ola {
  pid: number;
  info: PtyInfo | null;
  cols: number;
  rows: number;
}

/** PtyProcess que fala com um guardião. Guarda o que chega antes de o gerenciador ligar os callbacks. */
export class ProcGuardado implements PtyProcess {
  private sock: Socket | null = null;
  private resto = '';
  private aEnviar: string[] = [];
  private dados: ((d: string) => void)[] = [];
  private fins: ((e: { exitCode: number }) => void)[] = [];
  private guardados: string[] = [];
  private fim: number | null = null;
  private solto = false;
  /** Primeira mensagem do guardião (quem ele é); rejeita se não conectar. */
  readonly ola: Promise<Ola>;
  private olaOk!: (o: Ola) => void;
  private olaFalha!: (e: Error) => void;

  constructor(
    readonly pid: number,
    private readonly caminho: string,
  ) {
    this.ola = new Promise((ok, falha) => {
      this.olaOk = ok;
      this.olaFalha = falha;
    });
    this.ola.catch(() => {});
    this.conectar(0);
  }

  private conectar(tentativa: number): void {
    const s = connect(this.caminho);
    s.setEncoding('utf8');
    s.on('connect', () => {
      this.sock = s;
      for (const m of this.aEnviar) s.write(m);
      this.aEnviar = [];
    });
    s.on('data', (c: string) => this.receber(c));
    s.on('error', () => {
      // o socket ainda não existe (guardião subindo): tenta de novo por um instante
      if (!this.sock && tentativa < 20 && !this.solto) setTimeout(() => this.conectar(tentativa + 1), 100);
      else if (!this.sock) this.olaFalha(new Error('guardião fora do ar'));
    });
    s.on('close', () => {
      if (this.sock !== s) return;
      this.sock = null;
      // o guardião sumiu sem avisar o fim (morto à força): a sessão acabou
      if (!this.solto && this.fim === null) this.terminar(-1);
    });
  }

  private receber(c: string): void {
    this.resto += c;
    let i: number;
    while ((i = this.resto.indexOf('\n')) >= 0) {
      const linha = this.resto.slice(0, i);
      this.resto = this.resto.slice(i + 1);
      let m: { t?: string; d?: unknown; code?: unknown } & Partial<Ola>;
      try {
        m = JSON.parse(linha);
      } catch {
        continue;
      }
      if (m.t === 'ola') this.olaOk({ pid: Number(m.pid), info: m.info ?? null, cols: Number(m.cols) || 100, rows: Number(m.rows) || 30 });
      else if ((m.t === 'tela' || m.t === 'd') && typeof m.d === 'string' && m.d) this.emitir(m.d);
      else if (m.t === 'fim') this.terminar(typeof m.code === 'number' ? m.code : 0);
    }
  }

  private emitir(d: string): void {
    if (this.dados.length) for (const cb of this.dados) cb(d);
    else this.guardados.push(d);
  }

  private terminar(code: number): void {
    if (this.fim !== null) return;
    this.fim = code;
    this.enviar({ t: 'ok' });
    for (const cb of this.fins) cb({ exitCode: code });
  }

  private enviar(m: unknown): void {
    const linha = JSON.stringify(m) + '\n';
    if (this.sock && !this.sock.destroyed) this.sock.write(linha);
    else this.aEnviar.push(linha);
  }

  onData(cb: (data: string) => void): void {
    this.dados.push(cb);
    const antes = this.guardados;
    this.guardados = [];
    for (const d of antes) cb(d);
  }

  onExit(cb: (e: { exitCode: number }) => void): void {
    this.fins.push(cb);
    if (this.fim !== null) cb({ exitCode: this.fim });
  }

  write(data: string): void {
    this.enviar({ t: 'w', d: data });
  }

  resize(cols: number, rows: number): void {
    this.enviar({ t: 'r', c: cols, r: rows });
  }

  kill(): void {
    this.enviar({ t: 'k' });
  }

  /** O PtyInfo do servidor, para o guardião devolver depois de um reinício (mesmo id). */
  registrar(info: PtyInfo): void {
    this.enviar({ t: 'info', info });
  }

  /** Servidor saindo: larga o guardião sem encerrar a sessão. */
  soltar(): void {
    this.solto = true;
    this.sock?.end();
    this.sock = null;
  }
}

export interface OpcoesGuardiao {
  /** Pasta dos sockets (~/.escritorio/ptys). */
  dir: string;
  /** O guardiao.js (ou .ts com o tsx, nos testes). */
  script: string;
  node?: string;
  execArgv?: string[];
}

/** SpawnPty que abre cada sessão por um guardião (espera ele subir: o PID do Claude vem dele). */
export function spawnGuardado(o: OpcoesGuardiao): SpawnPty {
  return (file, args, opts) => {
    mkdirSync(o.dir, { recursive: true, mode: 0o700 });
    chmodSync(dirname(o.dir), 0o700);
    const specPath = join(o.dir, `novo-${randomUUID()}.json`);
    const spec: SpecGuardiao = { file, args, cwd: opts.cwd, cols: opts.cols, rows: opts.rows, env: opts.env, dir: o.dir };
    writeFileSync(specPath, JSON.stringify(spec), { mode: 0o600 });
    const r = spawnSync(o.node ?? process.execPath, [...(o.execArgv ?? []), o.script, 'iniciar', specPath], { encoding: 'utf8', timeout: 20_000 });
    const pid = Number(String(r.stdout ?? '').trim().split('\n')[0]);
    if (!Number.isSafeInteger(pid) || pid <= 0) {
      rmSync(specPath, { force: true });
      throw new Error(String(r.stderr ?? '').trim() || r.error?.message || 'o guardião não abriu o terminal');
    }
    return new ProcGuardado(pid, socketDe(o.dir, pid));
  };
}

/** Guardiões que ficaram rodando (servidor reiniciado): conecta em cada um e devolve os que têm sessão. */
export async function acharGuardados(dir: string): Promise<{ proc: ProcGuardado; info: PtyInfo; cols: number; rows: number }[]> {
  let nomes: string[] = [];
  try {
    nomes = readdirSync(dir).filter((n) => /^\d+\.sock$/.test(n));
  } catch {
    return [];
  }
  const achados = await Promise.all(
    nomes.map(async (n) => {
      const pid = Number(n.slice(0, -5));
      const proc = new ProcGuardado(pid, join(dir, n));
      const ola = await Promise.race([proc.ola, new Promise<null>((ok) => setTimeout(() => ok(null), 3000))]).catch(() => null);
      if (!ola) {
        // guardião morto: limpa o que sobrou dele
        proc.soltar();
        rmSync(socketDe(dir, pid), { force: true });
        rmSync(registroDe(dir, pid), { force: true });
        return null;
      }
      if (!ola.info) {
        // sessão que o servidor anterior nem chegou a registrar: não há como mostrar, então encerra
        proc.kill();
        return null;
      }
      return { proc, info: ola.info, cols: ola.cols, rows: ola.rows };
    }),
  );
  return achados.filter((x): x is NonNullable<typeof x> => x !== null);
}
