// O guardião de verdade (node-pty + tsx): a sessão continua depois que o "servidor" larga o guardião, volta com a
// tela, e encerrar encerra tudo.
import { existsSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';
import { tempDir } from '../test/fixtures';
import { acharGuardados, spawnGuardado, type ProcGuardado } from './guardado';

const SCRIPT = resolve(__dirname, 'guardiao.ts');

function esperar(cond: () => boolean, ms = 8000): Promise<void> {
  const ate = Date.now() + ms;
  return new Promise((ok, falha) => {
    const v = () => (cond() ? ok() : Date.now() > ate ? falha(new Error('tempo esgotado')) : setTimeout(v, 50));
    v();
  });
}

let temPty = true;
try {
  await import('node-pty');
} catch {
  temPty = false;
}

describe.skipIf(!temPty)('terminais guardados', () => {
  it('a sessão sobrevive ao servidor, volta com a tela e encerra de verdade', async () => {
    const tmp = tempDir();
    const dir = `${tmp.dir}/ptys`;
    try {
      const spawn = spawnGuardado({ dir, script: SCRIPT, execArgv: ['--import', 'tsx'] });
      const proc = spawn('/bin/sh', ['-c', 'echo oi-do-guardiao; read x; echo "lido:$x"; sleep 60'], { cwd: tmp.dir, cols: 80, rows: 24, env: process.env }) as ProcGuardado;
      let saida = '';
      proc.onData((d) => (saida += d));
      await esperar(() => saida.includes('oi-do-guardiao'));
      const info = { id: `p7-${proc.pid}`, pid: proc.pid, cwd: tmp.dir, account: 'x', agentId: `x:${proc.pid}`, startedAt: 1 };
      proc.registrar(info);
      proc.write('abc\r');
      await esperar(() => saida.includes('lido:abc'));

      // o servidor cai: larga o guardião sem encerrar
      proc.soltar();
      await new Promise((r) => setTimeout(r, 200));
      expect(existsSync(`${dir}/${proc.pid}.sock`)).toBe(true);

      // o servidor novo acha o guardião, com o mesmo PtyInfo e a tela de antes
      const achados = await acharGuardados(dir);
      expect(achados).toHaveLength(1);
      expect(achados[0].info.id).toBe(info.id);
      let tela = '';
      const novo = achados[0].proc;
      novo.onData((d) => (tela += d));
      await esperar(() => tela.includes('oi-do-guardiao') && tela.includes('lido:abc'));

      // encerrar: o processo sai, o fim chega e o guardião some
      let fim: number | null = null;
      novo.onExit(({ exitCode }) => (fim = exitCode));
      novo.kill();
      await esperar(() => fim !== null);
      await esperar(() => readdirSync(dir).filter((n) => n.endsWith('.sock')).length === 0);
    } finally {
      tmp.cleanup();
    }
  }, 30_000);

  it('limpa o socket de um guardião que morreu', async () => {
    const tmp = tempDir();
    const dir = `${tmp.dir}/ptys`;
    try {
      const { mkdirSync, writeFileSync } = await import('node:fs');
      mkdirSync(dir, { recursive: true });
      writeFileSync(`${dir}/999999.sock`, '');
      writeFileSync(`${dir}/999999.json`, '{}');
      expect(await acharGuardados(dir)).toEqual([]);
      expect(existsSync(`${dir}/999999.sock`)).toBe(false);
      expect(existsSync(`${dir}/999999.json`)).toBe(false);
    } finally {
      tmp.cleanup();
    }
  }, 15_000);
});

describe('pasta dos guardiões', () => {
  it('fica na pasta de execução do usuário, curta e diferente por pasta de dados', async () => {
    const { pastaDosGuardioes } = await import('./guardiao-comum');
    const env = { XDG_RUNTIME_DIR: '/run/user/1000' };
    const a = pastaDosGuardioes('/home/eu/.escritorio', env);
    const b = pastaDosGuardioes('/tmp/um/caminho/muito/comprido/de/teste/data', env);
    expect(a.startsWith('/run/user/1000/escritorio/')).toBe(true);
    expect(a).not.toBe(b);
    // um socket <pid>.sock ali cabe com folga no limite de ~100 caracteres
    expect(`${b}/4194304.sock`.length).toBeLessThan(60);
  });
});
