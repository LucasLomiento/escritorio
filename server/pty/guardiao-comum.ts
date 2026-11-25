// O que o guardião (pty/guardiao.ts) e o servidor (pty/guardado.ts) combinam: onde ficam o socket e o registro de
// cada sessão e o que vai neles. À parte para o servidor não carregar o programa do guardião.
import { createHash } from 'node:crypto';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import type { PtyInfo } from '../../shared/types';

export interface SpecGuardiao {
  file: string;
  args: string[];
  cwd: string;
  cols: number;
  rows: number;
  env: NodeJS.ProcessEnv;
  /** Pasta dos sockets e dos registros (~/.escritorio/ptys). */
  dir: string;
}

/** Registro ao lado do socket: o que o servidor novo precisa para reconectar. */
export interface RegistroGuardiao {
  pid: number;
  guardiao: number;
  info: PtyInfo | null;
  cols: number;
  rows: number;
  exitCode?: number;
}

export const socketDe = (dir: string, pid: number) => join(dir, `${pid}.sock`);
export const registroDe = (dir: string, pid: number) => join(dir, `${pid}.json`);

/**
 * Pasta dos sockets: a pasta de execução do usuário (/run/user/<uid>, só dele e própria para sockets), com um nome
 * curto por pasta de dados (o Escritório de teste não enxerga as sessões do de verdade). Caminho de socket tem limite
 * de uns 100 caracteres, por isso não fica dentro da pasta de dados.
 */
export function pastaDosGuardioes(dataDir: string, env: NodeJS.ProcessEnv = process.env): string {
  const base = env.XDG_RUNTIME_DIR?.trim() || join(tmpdir(), `escritorio-${process.getuid?.() ?? 'u'}`);
  return join(base, 'escritorio', createHash('sha1').update(dataDir).digest('hex').slice(0, 10));
}
