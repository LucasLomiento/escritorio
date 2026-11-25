// IDE (só leitura): o git de um projeto. Só comandos de leitura, sempre com GIT_OPTIONAL_LOCKS=0 (o status não
// pega o lock do índice, então não briga com o git que o Claude estiver rodando ao mesmo tempo), sem prompt e sem
// fsmonitor. Caminhos sempre depois de "--" e relativos à pasta da sala ("./caminho" no git show).
import { execFile, spawn } from 'node:child_process';
import { tr } from '../../shared/i18n';
import { IdeError, looksBinary, MAX_QUICK_FILES, MAX_TEXT_BYTES, readFileView, safeRelative } from './workspace';

const GIT_ENV = { ...process.env, GIT_OPTIONAL_LOCKS: '0', GIT_TERMINAL_PROMPT: '0', LC_ALL: 'C' };
const BASE_ARGS = ['-c', 'core.fsmonitor=false', '-c', 'core.quotepath=false', '-c', 'color.ui=false'];

/** Roda o git na pasta; devolve stdout em Buffer. Código de saída != 0 vira erro (com o stderr). */
export function git(cwd: string, args: string[], opts: { maxBuffer?: number; ok?: number[] } = {}): Promise<Buffer> {
  return new Promise((resolve, reject) => {
    execFile('git', [...BASE_ARGS, ...args], { cwd, env: GIT_ENV, encoding: 'buffer', timeout: 15_000, maxBuffer: opts.maxBuffer ?? 32 * 1024 * 1024 }, (err, stdout, stderr) => {
      const code = err && typeof (err as NodeJS.ErrnoException & { code?: unknown }).code === 'number' ? (err as unknown as { code: number }).code : err ? -1 : 0;
      if (err && !(opts.ok ?? []).includes(code)) reject(new Error(String(stderr || err.message).trim()));
      else resolve(stdout);
    });
  });
}

export async function isRepo(cwd: string): Promise<boolean> {
  try {
    return (await git(cwd, ['rev-parse', '--is-inside-work-tree'])).toString().trim() === 'true';
  } catch {
    return false;
  }
}

export type ChangeKind = 'modified' | 'added' | 'deleted' | 'renamed' | 'untracked' | 'conflict' | 'typechange';

export interface Change {
  path: string;
  /** Caminho antigo (renomeado/copiado). */
  orig?: string;
  /** Status no índice (staged) e na árvore de trabalho, como no `git status --short` ('.' = sem mudança). */
  x: string;
  y: string;
  kind: ChangeKind;
  added?: number;
  removed?: number;
}

export interface GitStatus {
  repo: true;
  branch: string | null;
  /** Commit atual (curto); null antes do primeiro commit. */
  head: string | null;
  upstream?: string;
  ahead?: number;
  behind?: number;
  changes: Change[];
}

function kindOf(x: string, y: string): ChangeKind {
  if (x === 'U' || y === 'U' || (x === 'A' && y === 'A') || (x === 'D' && y === 'D')) return 'conflict';
  const s = x !== '.' ? x : y;
  if (s === 'A') return 'added';
  if (s === 'D' || y === 'D') return 'deleted';
  if (s === 'R' || s === 'C') return 'renamed';
  if (s === 'T') return 'typechange';
  return 'modified';
}

/** Interpreta `git status --porcelain=v2 -z --branch`. */
export function parseStatusV2(out: string): Omit<GitStatus, 'repo'> {
  const st: Omit<GitStatus, 'repo'> = { branch: null, head: null, changes: [] };
  const campos = out.split('\0');
  for (let i = 0; i < campos.length; i++) {
    const linha = campos[i];
    if (!linha) continue;
    if (linha.startsWith('# branch.oid ')) {
      const oid = linha.slice(13);
      st.head = oid === '(initial)' ? null : oid.slice(0, 8);
    } else if (linha.startsWith('# branch.head ')) {
      const b = linha.slice(14);
      st.branch = b === '(detached)' ? null : b;
    } else if (linha.startsWith('# branch.upstream ')) st.upstream = linha.slice(18);
    else if (linha.startsWith('# branch.ab ')) {
      const m = /^\+(\d+) -(\d+)$/.exec(linha.slice(12));
      if (m) {
        st.ahead = Number(m[1]);
        st.behind = Number(m[2]);
      }
    } else if (linha[0] === '1' || linha[0] === 'u') {
      // 1 XY sub mH mI mW hH hI caminho | u XY sub m1 m2 m3 mW h1 h2 h3 caminho
      const partes = linha.split(' ');
      const xy = partes[1];
      const path = partes.slice(linha[0] === '1' ? 8 : 10).join(' ');
      st.changes.push({ path, x: xy[0], y: xy[1], kind: linha[0] === 'u' ? 'conflict' : kindOf(xy[0], xy[1]) });
    } else if (linha[0] === '2') {
      // 2 XY sub mH mI mW hH hI Xscore caminho \0 caminhoAntigo
      const partes = linha.split(' ');
      const xy = partes[1];
      const path = partes.slice(9).join(' ');
      const orig = campos[++i];
      st.changes.push({ path, orig, x: xy[0], y: xy[1], kind: 'renamed' });
    } else if (linha[0] === '?') {
      st.changes.push({ path: linha.slice(2), x: '?', y: '?', kind: 'untracked' });
    }
  }
  return st;
}

/** Linhas +/− por arquivo de `git diff --numstat -z` (binário fica sem números). */
export function parseNumstat(out: string): Map<string, { added: number; removed: number }> {
  const m = new Map<string, { added: number; removed: number }>();
  const campos = out.split('\0');
  for (let i = 0; i < campos.length; i++) {
    const c = campos[i];
    if (!c) continue;
    const mm = /^(-|\d+)\t(-|\d+)\t(.*)$/s.exec(c);
    if (!mm) continue;
    let path = mm[3];
    // renomeado: "add\tdel\t" seguido de \0antigo\0novo
    if (path === '') {
      i++;
      path = campos[++i] ?? '';
    }
    if (mm[1] !== '-') m.set(path, { added: Number(mm[1]), removed: Number(mm[2]) });
  }
  return m;
}

export async function status(cwd: string): Promise<GitStatus | { repo: false }> {
  if (!(await isRepo(cwd))) return { repo: false };
  const out = (await git(cwd, ['status', '--porcelain=v2', '-z', '--branch', '--untracked-files=all', '--', '.'])).toString('utf8');
  const st = parseStatusV2(out);
  // +/− em relação ao último commit (o que mudou desde ele, no índice ou não)
  if (st.head) {
    try {
      const num = parseNumstat((await git(cwd, ['diff', '--numstat', '-z', '-M', 'HEAD', '--', '.'])).toString('utf8'));
      for (const c of st.changes) {
        const n = num.get(c.path);
        if (n) Object.assign(c, n);
      }
    } catch {
      /* sem números */
    }
  }
  // Os caminhos do git são relativos à raiz do repositório; a sala pode ser uma subpasta dele.
  const prefixo = (await git(cwd, ['rev-parse', '--show-prefix'])).toString('utf8').trim();
  if (prefixo) {
    for (const c of st.changes) {
      if (c.path.startsWith(prefixo)) c.path = c.path.slice(prefixo.length);
      if (c.orig?.startsWith(prefixo)) c.orig = c.orig.slice(prefixo.length);
    }
  }
  st.changes.sort((a, b) => a.path.localeCompare(b.path));
  return { repo: true, ...st };
}

/** Arquivos para a busca rápida: os do git (rastreados e novos que não estão no .gitignore). */
export async function listFiles(cwd: string): Promise<{ files: string[]; truncated: boolean }> {
  const out = (await git(cwd, ['ls-files', '-z', '--cached', '--others', '--exclude-standard', '--', '.'], { maxBuffer: 64 * 1024 * 1024 })).toString('utf8');
  // rastreados que foram apagados do disco não entram
  const apagados = new Set((await git(cwd, ['ls-files', '-z', '--deleted', '--', '.'])).toString('utf8').split('\0').filter(Boolean));
  const todos = [...new Set(out.split('\0').filter((f) => f && !apagados.has(f)))];
  return { files: todos.slice(0, MAX_QUICK_FILES), truncated: todos.length > MAX_QUICK_FILES };
}

const REF = /^[0-9a-f]{4,64}$/i;

/** Conteúdo de um arquivo numa revisão (`HEAD`, um commit ou ":" para o índice). null se não existe nela. */
async function showAt(cwd: string, rev: string, rel: string): Promise<Buffer | null> {
  try {
    return await git(cwd, ['show', `${rev}:./${rel}`], { maxBuffer: MAX_TEXT_BYTES + 1 });
  } catch {
    return null;
  }
}

export type DiffView =
  | { path: string; kind: 'text'; old: string; new: string; oldLabel: string; newLabel: string }
  | { path: string; kind: 'binary' | 'large' };

/**
 * As duas versões de um arquivo para o diff.
 * - sem `ref`: último commit (HEAD) x o que está no disco (tudo que mudou e ainda não foi commitado);
 * - com `ref` (um commit): o pai dele x ele.
 */
export async function diffSides(cwd: string, relRaw: unknown, opts: { ref?: unknown; orig?: unknown } = {}): Promise<DiffView> {
  const rel = safeRelative(relRaw);
  const orig = opts.orig === undefined || opts.orig === '' ? rel : safeRelative(opts.orig);
  if (!rel) throw new IdeError(400, tr('caminho ausente'));
  let oldBuf: Buffer | null;
  let newBuf: Buffer | null;
  let oldLabel: string;
  let newLabel: string;
  if (opts.ref !== undefined && opts.ref !== '') {
    if (typeof opts.ref !== 'string' || !REF.test(opts.ref)) throw new IdeError(400, tr('commit inválido'));
    const ref = opts.ref;
    oldBuf = await showAt(cwd, `${ref}^`, orig);
    newBuf = await showAt(cwd, ref, rel);
    oldLabel = `${ref.slice(0, 8)}^`;
    newLabel = ref.slice(0, 8);
  } else {
    oldBuf = await showAt(cwd, 'HEAD', orig);
    try {
      const v = await readFileView(cwd, rel);
      if (v.kind === 'large') return { path: rel, kind: 'large' };
      if (v.kind !== 'text') return { path: rel, kind: 'binary' };
      newBuf = Buffer.from(v.text, 'utf8');
    } catch (err) {
      if (err instanceof IdeError && err.status === 404) newBuf = null;
      else throw err;
    }
    oldLabel = 'HEAD';
    newLabel = tr('no disco');
  }
  if ((oldBuf && oldBuf.length > MAX_TEXT_BYTES) || (newBuf && newBuf.length > MAX_TEXT_BYTES)) return { path: rel, kind: 'large' };
  if ((oldBuf && looksBinary(oldBuf)) || (newBuf && looksBinary(newBuf))) return { path: rel, kind: 'binary' };
  return { path: rel, kind: 'text', old: oldBuf?.toString('utf8') ?? '', new: newBuf?.toString('utf8') ?? '', oldLabel, newLabel };
}

export interface BranchInfo {
  name: string;
  upstream?: string;
  at: number;
  subject: string;
  current: boolean;
}
export interface CommitInfo {
  sha: string;
  short: string;
  author: string;
  at: number;
  subject: string;
}

/** Branches locais (as mais recentes primeiro) e os últimos commits do branch atual. */
export async function branches(cwd: string): Promise<{ branches: BranchInfo[]; commits: CommitInfo[] }> {
  const atual = (await git(cwd, ['branch', '--show-current'])).toString('utf8').trim();
  const refs = (await git(cwd, ['for-each-ref', '--sort=-committerdate', '--count=60', '--format=%(refname:short)%00%(upstream:short)%00%(committerdate:unix)%00%(subject)%00', 'refs/heads'])).toString('utf8');
  const lista: BranchInfo[] = [];
  const campos = refs.split('\0');
  for (let i = 0; i + 3 < campos.length; i += 4) {
    const name = campos[i].replace(/^\n/, '');
    if (!name) continue;
    const b: BranchInfo = { name, at: Number(campos[i + 2]) * 1000, subject: campos[i + 3], current: name === atual };
    if (campos[i + 1]) b.upstream = campos[i + 1];
    lista.push(b);
  }
  let commits: CommitInfo[] = [];
  try {
    const log = (await git(cwd, ['log', '-n', '50', '--format=%H%x00%h%x00%an%x00%at%x00%s%x00', '--', '.'])).toString('utf8');
    const c = log.split('\0');
    for (let i = 0; i + 4 < c.length; i += 5) {
      const sha = c[i].replace(/^\n/, '');
      if (!sha) continue;
      commits.push({ sha, short: c[i + 1], author: c[i + 2], at: Number(c[i + 3]) * 1000, subject: c[i + 4] });
    }
  } catch {
    commits = []; // sem commits ainda
  }
  return { branches: lista, commits };
}

/** Arquivos mudados num commit (relativos à pasta da sala). */
export async function commitFiles(cwd: string, refRaw: unknown): Promise<{ sha: string; files: Change[] }> {
  if (typeof refRaw !== 'string' || !REF.test(refRaw)) throw new IdeError(400, tr('commit inválido'));
  const out = (await git(cwd, ['show', '--format=', '--name-status', '-z', '-M', '--relative', refRaw, '--', '.'])).toString('utf8');
  const campos = out.split('\0').filter((x, i, a) => x !== '' || i < a.length - 1);
  const files: Change[] = [];
  for (let i = 0; i < campos.length; i++) {
    const s = campos[i].trim();
    if (!s) continue;
    const letra = s[0];
    if (letra === 'R' || letra === 'C') {
      const orig = campos[++i];
      const path = campos[++i];
      files.push({ path, orig, x: letra, y: '.', kind: 'renamed' });
    } else {
      const path = campos[++i];
      files.push({ path, x: letra, y: '.', kind: kindOf(letra, '.') });
    }
  }
  return { sha: refRaw, files };
}

/** Quais destes caminhos (relativos à pasta da sala) o .gitignore ignora, como o Zed mostra esmaecidos. */
export function ignorados(cwd: string, caminhos: string[]): Promise<Set<string>> {
  return new Promise((resolve) => {
    if (!caminhos.length) return resolve(new Set());
    const filho = spawn('git', [...BASE_ARGS, 'check-ignore', '-z', '--stdin'], { cwd, env: GIT_ENV, stdio: ['pipe', 'pipe', 'ignore'] });
    let out = '';
    const fim = setTimeout(() => filho.kill(), 10_000);
    filho.stdout.setEncoding('utf8');
    filho.stdout.on('data', (d: string) => (out += d));
    filho.on('error', () => resolve(new Set()));
    filho.on('close', () => {
      clearTimeout(fim);
      resolve(new Set(out.split('\0').filter(Boolean)));
    });
    filho.stdin.end(caminhos.join('\0') + '\0');
  });
}
