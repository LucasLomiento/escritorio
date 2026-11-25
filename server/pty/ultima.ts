// "Continuar conversa": a conversa mais recente do Claude Code numa pasta, como o `claude --continue` acha. O Claude
// guarda cada pasta em <conta>/projects/<caminho com tudo que não é letra ou número trocado por "-">/<sessão>.jsonl;
// os subagentes ficam em subpastas e não contam. Sessões abertas agora (no escritório) ficam de fora, para não abrir
// a mesma conversa duas vezes.
import { readdirSync, statSync } from 'node:fs';
import { join } from 'node:path';

const SESSAO = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

/** Nome da pasta do projeto dentro de `projects/`. */
export function pastaDoProjeto(cwd: string): string {
  return cwd.replace(/[^a-zA-Z0-9]/g, '-');
}

export function ultimaConversa(contaDir: string, cwd: string, abertas: ReadonlySet<string> = new Set()): { sessionId: string; at: number } | null {
  const dir = join(contaDir, 'projects', pastaDoProjeto(cwd));
  let nomes: string[];
  try {
    nomes = readdirSync(dir);
  } catch {
    return null;
  }
  let melhor: { sessionId: string; at: number } | null = null;
  for (const nome of nomes) {
    if (!nome.endsWith('.jsonl')) continue;
    const id = nome.slice(0, -6);
    if (!SESSAO.test(id) || abertas.has(id)) continue;
    try {
      const st = statSync(join(dir, nome));
      if (!st.isFile() || st.size === 0) continue;
      if (!melhor || st.mtimeMs > melhor.at) melhor = { sessionId: id, at: st.mtimeMs };
    } catch {
      /* sumiu no meio */
    }
  }
  return melhor;
}
