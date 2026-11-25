// Chamadas à API da IDE (server/http/ide.ts): tudo GET, tudo relativo a uma sala.
import { tr } from '../../../shared/i18n';

export interface DirEntry {
  name: string;
  path: string;
  type: 'dir' | 'file' | 'link';
  size?: number;
  heavy?: true;
  ignored?: true;
}

export type FileView =
  | { path: string; size: number; kind: 'text'; text: string }
  | { path: string; size: number; kind: 'image'; mime: string }
  | { path: string; size: number; kind: 'binary' | 'large' };

export type ChangeKind = 'modified' | 'added' | 'deleted' | 'renamed' | 'untracked' | 'conflict' | 'typechange';

export interface Change {
  path: string;
  orig?: string;
  x: string;
  y: string;
  kind: ChangeKind;
  added?: number;
  removed?: number;
}

export type GitStatus =
  | { repo: false }
  | { repo: true; branch: string | null; head: string | null; upstream?: string; ahead?: number; behind?: number; changes: Change[] };

export type DiffView =
  | { path: string; kind: 'text'; old: string; new: string; oldLabel: string; newLabel: string }
  | { path: string; kind: 'binary' | 'large' };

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

async function get<T>(rota: string, params: Record<string, string | undefined>): Promise<T> {
  const q = new URLSearchParams();
  for (const [k, v] of Object.entries(params)) if (v !== undefined) q.set(k, v);
  let res: Response;
  try {
    res = await fetch(`/api/ide/${rota}?${q}`, { cache: 'no-store' });
  } catch {
    throw new Error(tr('o servidor não respondeu'));
  }
  const j = (await res.json().catch(() => ({}))) as T & { error?: string };
  if (!res.ok) throw new Error(j.error ?? tr('erro {0}', [res.status]));
  return j;
}

export const ideApi = {
  tree: (room: string, dir: string) => get<{ path: string; entries: DirEntry[]; truncated: boolean }>('tree', { room, dir }),
  file: (room: string, path: string) => get<FileView>('file', { room, path }),
  files: (room: string) => get<{ files: string[]; truncated: boolean }>('files', { room }),
  git: (room: string) => get<GitStatus>('git', { room }),
  diff: (room: string, path: string, opts: { ref?: string; orig?: string } = {}) => get<DiffView>('diff', { room, path, ref: opts.ref, orig: opts.orig }),
  branches: (room: string) => get<{ branches: BranchInfo[]; commits: CommitInfo[] }>('branches', { room }),
  commit: (room: string, ref: string) => get<{ sha: string; files: Change[] }>('commit', { room, ref }),
  rawUrl: (room: string, path: string) => `/api/ide/raw?${new URLSearchParams({ room, path })}`,
};
