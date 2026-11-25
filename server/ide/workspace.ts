// IDE (só leitura): arquivos de um projeto do escritório. Tudo parte da pasta de uma sala e nunca sai dela:
// caminho absoluto, "..", NUL e link simbólico que aponta para fora são recusados. Nada aqui escreve no disco.
import { lstat, readdir, readFile, realpath, stat } from 'node:fs/promises';
import { extname, isAbsolute, join, normalize, relative, resolve, sep } from 'node:path';
import { tr } from '../../shared/i18n';

export class IdeError extends Error {
  constructor(
    readonly status: number,
    message: string,
  ) {
    super(message);
  }
}

/** Texto até este tamanho abre no visualizador; acima, só o aviso. */
export const MAX_TEXT_BYTES = 2 * 1024 * 1024;
/** Imagem até este tamanho é servida para o <img>. */
export const MAX_IMAGE_BYTES = 15 * 1024 * 1024;
/** Entradas por pasta (acima disso a lista vem cortada). */
export const MAX_DIR_ENTRIES = 5000;
/** Arquivos na busca rápida (Ctrl+P). */
export const MAX_QUICK_FILES = 60_000;

/** Pastas que não valem a pena abrir sozinhas: aparecem esmaecidas e fechadas. */
export const HEAVY_DIRS = new Set(['node_modules', '.venv', 'venv', '__pycache__', 'dist', 'build', 'target', '.next', '.nuxt', '.cache', 'coverage', '.turbo', '.svelte-kit', 'vendor', '.gradle', '.idea']);

export const IMAGE_TYPES: Record<string, string> = {
  '.png': 'image/png',
  '.jpg': 'image/jpeg',
  '.jpeg': 'image/jpeg',
  '.gif': 'image/gif',
  '.webp': 'image/webp',
  '.bmp': 'image/bmp',
  '.ico': 'image/x-icon',
  '.avif': 'image/avif',
  '.svg': 'image/svg+xml',
};

/**
 * Caminho relativo seguro (para o git, que trabalha com caminhos que podem não existir mais no disco, como um
 * arquivo apagado): sem NUL, sem absoluto, sem sair da raiz. Devolve o caminho normalizado com "/".
 */
export function safeRelative(rel: unknown): string {
  if (typeof rel !== 'string') throw new IdeError(400, tr('caminho ausente'));
  if (rel.includes('\0')) throw new IdeError(400, tr('caminho inválido'));
  const r = rel.replace(/\\/g, '/').replace(/^\.\/+/, '');
  if (r === '' || r === '.') return '';
  if (isAbsolute(r)) throw new IdeError(400, tr('caminho absoluto não é aceito'));
  const n = normalize(r).split(sep).join('/');
  if (n === '..' || n.startsWith('../')) throw new IdeError(403, tr('fora do projeto'));
  return n.replace(/\/+$/, '');
}

const dentro = (raiz: string, p: string) => p === raiz || p.startsWith(raiz + sep);

/** Caminho real de algo que existe dentro da raiz (seguindo links, que também precisam ficar dentro). */
export async function resolveInside(root: string, rel: unknown): Promise<{ real: string; rel: string; realRoot: string }> {
  const r = safeRelative(rel);
  let realRoot: string;
  try {
    realRoot = await realpath(root);
  } catch {
    throw new IdeError(404, tr('pasta do projeto não encontrada'));
  }
  const full = resolve(realRoot, r);
  if (!dentro(realRoot, full)) throw new IdeError(403, tr('fora do projeto'));
  let real: string;
  try {
    real = await realpath(full);
  } catch {
    throw new IdeError(404, tr('não encontrado'));
  }
  if (!dentro(realRoot, real)) throw new IdeError(403, tr('o link aponta para fora do projeto'));
  return { real, rel: r, realRoot };
}

export interface DirEntry {
  name: string;
  /** Caminho relativo à raiz do projeto, com "/". */
  path: string;
  type: 'dir' | 'file' | 'link';
  size?: number;
  /** Pasta pesada (node_modules, dist...): esmaecida e fechada. */
  heavy?: true;
  /** No .gitignore (esmaecido, como no Zed). */
  ignored?: true;
}

const comparar = new Intl.Collator('pt-BR', { numeric: true, sensitivity: 'base' }).compare;

export async function listDir(root: string, rel: unknown): Promise<{ path: string; entries: DirEntry[]; truncated: boolean }> {
  const { real, rel: base, realRoot } = await resolveInside(root, rel ?? '');
  const st = await stat(real);
  if (!st.isDirectory()) throw new IdeError(400, tr('não é uma pasta'));
  const dirents = await readdir(real, { withFileTypes: true });
  const entries: DirEntry[] = [];
  for (const d of dirents) {
    if (d.name === '.git') continue;
    const path = base ? `${base}/${d.name}` : d.name;
    let type: DirEntry['type'] = d.isDirectory() ? 'dir' : 'file';
    let size: number | undefined;
    if (d.isSymbolicLink()) {
      // link: vale como o alvo se o alvo estiver dentro do projeto; senão, fica como link (não abre)
      try {
        const alvo = await realpath(join(real, d.name));
        const sa = await stat(alvo);
        type = dentro(realRoot, alvo) ? (sa.isDirectory() ? 'dir' : 'file') : 'link';
      } catch {
        type = 'link';
      }
    } else if (!d.isDirectory() && !d.isFile()) {
      continue; // socket, fifo, dispositivo
    }
    if (type === 'file') {
      try {
        size = (await lstat(join(real, d.name))).size;
      } catch {
        /* sumiu no meio */
      }
    }
    const e: DirEntry = { name: d.name, path, type };
    if (size !== undefined) e.size = size;
    if (type === 'dir' && HEAVY_DIRS.has(d.name)) e.heavy = true;
    entries.push(e);
  }
  entries.sort((a, b) => (a.type === 'dir') !== (b.type === 'dir') ? (a.type === 'dir' ? -1 : 1) : comparar(a.name, b.name));
  const truncated = entries.length > MAX_DIR_ENTRIES;
  return { path: base, entries: truncated ? entries.slice(0, MAX_DIR_ENTRIES) : entries, truncated };
}

/** Conteúdo vira texto se não tiver NUL no começo e for UTF-8 quase todo válido. */
export function looksBinary(buf: Buffer): boolean {
  const n = Math.min(buf.length, 8000);
  for (let i = 0; i < n; i++) if (buf[i] === 0) return true;
  const txt = buf.subarray(0, n).toString('utf8');
  let ruins = 0;
  for (const ch of txt) if (ch === '�') ruins++;
  return ruins > n / 50;
}

export type FileView =
  | { path: string; size: number; kind: 'text'; text: string }
  | { path: string; size: number; kind: 'image'; mime: string }
  | { path: string; size: number; kind: 'binary' }
  | { path: string; size: number; kind: 'large' };

export async function readFileView(root: string, rel: unknown): Promise<FileView> {
  const { real, rel: path } = await resolveInside(root, rel);
  const st = await stat(real);
  if (!st.isFile()) throw new IdeError(400, tr('não é um arquivo'));
  const mime = IMAGE_TYPES[extname(real).toLowerCase()];
  if (mime && mime !== 'image/svg+xml') return { path, size: st.size, kind: 'image', mime };
  if (st.size > MAX_TEXT_BYTES) return mime ? { path, size: st.size, kind: 'image', mime } : { path, size: st.size, kind: 'large' };
  const buf = await readFile(real);
  if (looksBinary(buf)) return { path, size: st.size, kind: 'binary' };
  return { path, size: st.size, kind: 'text', text: buf.toString('utf8') };
}

/** Imagem crua para o <img> (só tipos de imagem, com limite de tamanho). */
export async function readImage(root: string, rel: unknown): Promise<{ mime: string; data: Buffer }> {
  const { real } = await resolveInside(root, rel);
  const mime = IMAGE_TYPES[extname(real).toLowerCase()];
  if (!mime) throw new IdeError(415, tr('não é uma imagem'));
  const st = await stat(real);
  if (!st.isFile()) throw new IdeError(400, tr('não é um arquivo'));
  if (st.size > MAX_IMAGE_BYTES) throw new IdeError(413, tr('imagem grande demais'));
  return { mime, data: await readFile(real) };
}

/** Lista de arquivos para a busca rápida quando a pasta não é um repositório git: varre pulando as pastas pesadas. */
export async function walkFiles(root: string, limit = MAX_QUICK_FILES): Promise<{ files: string[]; truncated: boolean }> {
  const realRoot = await realpath(root);
  const files: string[] = [];
  const fila: string[] = [''];
  while (fila.length && files.length < limit) {
    const rel = fila.shift()!;
    let dirents;
    try {
      dirents = await readdir(join(realRoot, rel), { withFileTypes: true });
    } catch {
      continue;
    }
    for (const d of dirents) {
      if (d.name === '.git' || HEAVY_DIRS.has(d.name)) continue;
      const p = rel ? `${rel}/${d.name}` : d.name;
      if (d.isDirectory()) fila.push(p);
      else if (d.isFile()) files.push(p);
      if (files.length >= limit) break;
    }
  }
  return { files: files.sort(comparar), truncated: fila.length > 0 || files.length >= limit };
}

export { relative };
