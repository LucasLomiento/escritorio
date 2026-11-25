// Caminhos clicáveis no terminal interativo: um caminho de arquivo ou pasta que o Claude escreveu (relativo à pasta da
// sessão, absoluto ou com ~/, com ou sem :linha:coluna) vira link e abre na IDE do centro. Só vira link o que existe
// dentro da pasta da sala (conferido no servidor por GET /api/ide/absoluto, a mesma regra da IDE).
import type { IBufferLine, ILink, ILinkProvider, Terminal } from '@xterm/xterm';

/** De onde a sessão roda: a sala (projeto) e a pasta da sessão. */
export interface ContextoCaminhos {
  room: string;
  /** Pasta da sala (absoluta). */
  raiz: string;
  /** Pasta onde a sessão roda (absoluta; normalmente a própria raiz). */
  cwd: string;
}

export interface Alvo {
  /** Relativo à raiz da sala ('' = a própria raiz). */
  rel: string;
  linha?: number;
  coluna?: number;
}

// Candidatos: com extensão (README.md, src/app.ts:12:5) ou com barra (src/componentes/, /home/x/proj, ~/Work).
const CANDIDATO = /(?:~\/|\.{1,2}\/|\/)?(?:[\w@+.-]+\/)*[\w@+-][\w@+.-]*\.[A-Za-z][\w-]{0,11}(?::\d+(?::\d+)?)?|(?:~\/|\.{1,2}\/|\/)?(?:[\w@+.-]+\/)+[\w@+.-]*/g;
const URL = /\b[a-z][a-z0-9+.-]*:\/\/\S+/gi;

/** Junta e normaliza (resolve . e ..); null se sair da raiz. */
function normalizar(partes: string[]): string | null {
  const out: string[] = [];
  for (const p of partes) {
    if (!p || p === '.') continue;
    if (p === '..') {
      if (!out.length) return null;
      out.pop();
    } else out.push(p);
  }
  return out.join('/');
}

/** Converte o texto de um caminho num alvo relativo à sala (sem conferir se existe). */
export function alvoDe(texto: string, ctx: ContextoCaminhos): Alvo | null {
  let t = texto.replace(/[.,]+$/, '');
  let linha: number | undefined;
  let coluna: number | undefined;
  const pos = /:(\d+)(?::(\d+))?$/.exec(t);
  if (pos) {
    linha = Number(pos[1]);
    coluna = pos[2] ? Number(pos[2]) : undefined;
    t = t.slice(0, pos.index);
  }
  if (!t) return null;
  const raiz = ctx.raiz.replace(/\/+$/, '');
  let abs: string;
  if (t.startsWith('/')) abs = t;
  else if (t.startsWith('~/')) {
    const casa = /^\/home\/[^/]+|^\/Users\/[^/]+|^\/root/.exec(raiz)?.[0];
    if (!casa) return null;
    abs = casa + t.slice(1);
  } else abs = `${ctx.cwd.replace(/\/+$/, '')}/${t}`;
  if (abs !== raiz && !abs.startsWith(raiz + '/')) return null;
  const rel = normalizar(abs.slice(raiz.length + 1).split('/'));
  if (rel === null) return null;
  return { rel, linha, coluna };
}

/** Texto da linha do buffer e, para cada caractere, a coluna (1..n) da célula onde ele está. */
function textoDaLinha(linha: IBufferLine): { texto: string; colunas: number[] } {
  let texto = '';
  const colunas: number[] = [];
  for (let x = 0; x < linha.length; x++) {
    const cel = linha.getCell(x);
    if (!cel || cel.getWidth() === 0) continue;
    const ch = cel.getChars() || ' ';
    for (let k = 0; k < ch.length; k++) colunas.push(x + 1);
    texto += ch;
  }
  return { texto, colunas };
}

/** Os trechos da linha que parecem caminhos (sem os endereços da web, que o outro link já cuida). */
export function candidatos(texto: string): { inicio: number; fim: number; texto: string }[] {
  const limpo = texto.replace(URL, (u) => ' '.repeat(u.length));
  const out: { inicio: number; fim: number; texto: string }[] = [];
  for (const m of limpo.matchAll(CANDIDATO)) {
    let s = m[0];
    // pontuação de fim de frase não faz parte do caminho
    s = s.replace(/[.,]+$/, '');
    if (s.length < 3 || s === '..' || s === '...') continue;
    out.push({ inicio: m.index, fim: m.index + s.length, texto: s });
  }
  return out;
}

type Tipo = 'file' | 'dir' | null;

/** Pasta do projeto que contém `cwd` (a mais funda), entre as salas que a IDE abre. */
export function salaDe(rooms: readonly { id: string; path: string }[], cwd: string, preferida?: string): ContextoCaminhos | null {
  const dentro = (r: { path: string }) => cwd === r.path || cwd.startsWith(r.path.replace(/\/+$/, '') + '/');
  const candidatas = rooms.filter((r) => !r.id.startsWith('demo') && dentro(r));
  const sala = candidatas.find((r) => r.id === preferida) ?? candidatas.sort((a, b) => b.path.length - a.path.length)[0];
  return sala ? { room: sala.id, raiz: sala.path, cwd } : null;
}

const cache = new Map<string, Promise<Tipo>>();
/** Se o caminho existe na sala (arquivo ou pasta), conferido no servidor; a resposta vale por 20 s. */
export function tipoNaSala(room: string, rel: string): Promise<Tipo> {
  const chave = `${room}\n${rel}`;
  let p = cache.get(chave);
  if (!p) {
    p = fetch(`/api/ide/absoluto?room=${encodeURIComponent(room)}&path=${encodeURIComponent(rel)}`, { cache: 'no-store' })
      .then((r) => (r.ok ? (r.json() as Promise<{ type?: string }>) : null))
      .then((j) => (j?.type === 'dir' ? 'dir' : j?.type === 'file' ? 'file' : null))
      .catch(() => null);
    cache.set(chave, p);
    // arquivos aparecem e somem enquanto o agente trabalha
    setTimeout(() => cache.delete(chave), 20_000);
    if (cache.size > 500) cache.delete(cache.keys().next().value!);
  }
  return p;
}

/** Cria o provedor de links do xterm. */
export function provedorDeCaminhos(
  term: Terminal,
  contexto: () => ContextoCaminhos | null,
  abrir: (ctx: ContextoCaminhos, alvo: Alvo, tipo: 'file' | 'dir') => void,
): ILinkProvider {
  const existe = tipoNaSala;
  return {
    provideLinks(y, callback) {
      const ctx = contexto();
      const linha = term.buffer.active.getLine(y - 1);
      if (!ctx || !linha) return callback(undefined);
      const { texto, colunas } = textoDaLinha(linha);
      const achados = candidatos(texto)
        .map((c) => ({ c, alvo: alvoDe(c.texto, ctx) }))
        .filter((x): x is { c: (typeof x)['c']; alvo: Alvo } => x.alvo !== null)
        .slice(0, 12);
      if (!achados.length) return callback(undefined);
      void Promise.all(achados.map((x) => existe(ctx.room, x.alvo.rel))).then((tipos) => {
        const links: ILink[] = [];
        achados.forEach(({ c, alvo }, i) => {
          const tipo = tipos[i];
          if (!tipo || colunas[c.inicio] === undefined) return;
          links.push({
            range: { start: { x: colunas[c.inicio], y }, end: { x: colunas[c.fim - 1], y } },
            text: c.texto,
            decorations: { underline: true, pointerCursor: true },
            activate: (e) => {
              if (e.button !== 0) return;
              abrir(ctx, alvo, tipo);
            },
          });
        });
        callback(links.length ? links : undefined);
      });
    },
  };
}
