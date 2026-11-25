import { execFileSync } from 'node:child_process';
import { mkdirSync, symlinkSync, writeFileSync, rmSync } from 'node:fs';
import { join } from 'node:path';
import { afterAll, beforeAll, describe, expect, it } from 'vitest';
import { setQuiet } from '../log';
import { tempDir } from '../test/fixtures';
import { branches, commitFiles, diffSides, ignorados, listFiles, parseNumstat, parseStatusV2, status } from './git';
import { IdeError, listDir, looksBinary, readFileView, readImage, resolveInside, safeRelative, walkFiles } from './workspace';
import { createIdeRoutes } from '../http/ide';
import type { IncomingMessage, ServerResponse } from 'node:http';

setQuiet(true);

const sh = (cwd: string, ...args: string[]) =>
  execFileSync('git', args, { cwd, env: { ...process.env, GIT_AUTHOR_NAME: 't', GIT_AUTHOR_EMAIL: 't@t', GIT_COMMITTER_NAME: 't', GIT_COMMITTER_EMAIL: 't@t' } }).toString();

describe('IDE: caminhos', () => {
  it('safeRelative recusa absoluto, "..", NUL e normaliza', () => {
    expect(safeRelative('src/a.ts')).toBe('src/a.ts');
    expect(safeRelative('./src//b/../a.ts')).toBe('src/a.ts');
    expect(safeRelative('')).toBe('');
    expect(() => safeRelative('/etc/passwd')).toThrow(IdeError);
    expect(() => safeRelative('../fora')).toThrow(IdeError);
    expect(() => safeRelative('a/../../fora')).toThrow(IdeError);
    expect(() => safeRelative('a\0b')).toThrow(IdeError);
    expect(() => safeRelative(undefined)).toThrow(IdeError);
  });

  it('detecta binário', () => {
    expect(looksBinary(Buffer.from('olá, mundo\n'))).toBe(false);
    expect(looksBinary(Buffer.from([0x89, 0x50, 0x4e, 0x47, 0, 0, 1]))).toBe(true);
  });
});

describe('IDE: arquivos do projeto', () => {
  const tmp = tempDir();
  const root = join(tmp.dir, 'projeto');
  const fora = join(tmp.dir, 'segredo');
  beforeAll(() => {
    mkdirSync(join(root, 'src', 'sub'), { recursive: true });
    mkdirSync(join(root, 'node_modules', 'x'), { recursive: true });
    mkdirSync(fora, { recursive: true });
    writeFileSync(join(root, 'src', 'a.ts'), 'export const a = 1;\n');
    writeFileSync(join(root, 'README.md'), '# oi\n');
    writeFileSync(join(root, 'img.png'), Buffer.from([0x89, 0x50, 0x4e, 0x47, 0, 0, 0, 1]));
    writeFileSync(join(root, 'dados.bin'), Buffer.from([1, 2, 0, 3]));
    writeFileSync(join(fora, 'chave.txt'), 'não pode ler\n');
    symlinkSync(join(fora, 'chave.txt'), join(root, 'atalho-fora.txt'));
    symlinkSync(join(fora), join(root, 'pasta-fora'));
    symlinkSync(join(root, 'src', 'a.ts'), join(root, 'atalho-dentro.ts'));
  });
  afterAll(() => tmp.cleanup());

  it('lista pastas primeiro, marca pesadas e links para fora', async () => {
    const r = await listDir(root, '');
    expect(r.entries.map((e) => [e.name, e.type, !!e.heavy])).toEqual([
      ['node_modules', 'dir', true],
      ['src', 'dir', false],
      ['atalho-dentro.ts', 'file', false],
      ['atalho-fora.txt', 'link', false],
      ['dados.bin', 'file', false],
      ['img.png', 'file', false],
      ['pasta-fora', 'link', false],
      ['README.md', 'file', false],
    ]);
    expect((await listDir(root, 'src')).entries.map((e) => e.path)).toEqual(['src/sub', 'src/a.ts']);
  });

  it('caminho real para arrastar ou copiar: só o que está dentro da sala', async () => {
    const rotas = createIdeRoutes({ roomPath: (id) => (id === 'sala' ? root : undefined) });
    const pedir = (q: string) =>
      new Promise<{ status: number; body: { path?: string; type?: string; error?: string } }>((done) => {
        let status = 0;
        const res = {
          headersSent: false,
          writeHead(s: number) {
            status = s;
            return this;
          },
          end(d: string) {
            done({ status, body: JSON.parse(d) });
          },
          destroy() {},
        } as unknown as ServerResponse;
        rotas({ method: 'GET' } as IncomingMessage, res, new URL(`http://127.0.0.1/api/ide/absoluto?${q}`));
      });
    const ok = await pedir('room=sala&path=src/a.ts');
    expect(ok.status).toBe(200);
    expect(ok.body.type).toBe('file');
    expect(ok.body.path?.endsWith('/projeto/src/a.ts')).toBe(true);
    expect((await pedir('room=sala&path=src')).body.type).toBe('dir');
    // o atalho que aponta para dentro vira o arquivo de verdade
    expect((await pedir('room=sala&path=atalho-dentro.ts')).body.path?.endsWith('/projeto/src/a.ts')).toBe(true);
    for (const q of ['room=sala&path=../segredo/chave.txt', 'room=sala&path=/etc/passwd', 'room=sala&path=atalho-fora.txt', 'room=sala&path=pasta-fora', 'room=outra&path=src/a.ts', 'room=sala&path=nao-existe.txt']) {
      const r = await pedir(q);
      expect(r.status, q).toBeGreaterThanOrEqual(400);
      expect(r.body.path, q).toBeUndefined();
    }
  });

  it('nunca sai da pasta: "..", absoluto e links para fora são recusados', async () => {
    await expect(readFileView(root, '../segredo/chave.txt')).rejects.toMatchObject({ status: 403 });
    await expect(readFileView(root, fora + '/chave.txt')).rejects.toMatchObject({ status: 400 });
    await expect(readFileView(root, 'atalho-fora.txt')).rejects.toMatchObject({ status: 403 });
    await expect(listDir(root, 'pasta-fora')).rejects.toMatchObject({ status: 403 });
    await expect(resolveInside(root, 'nao-existe.txt')).rejects.toMatchObject({ status: 404 });
    // link que aponta para dentro vale
    expect(await readFileView(root, 'atalho-dentro.ts')).toMatchObject({ kind: 'text', text: 'export const a = 1;\n' });
  });

  it('texto, imagem e binário', async () => {
    expect(await readFileView(root, 'README.md')).toMatchObject({ kind: 'text', text: '# oi\n' });
    expect(await readFileView(root, 'img.png')).toMatchObject({ kind: 'image', mime: 'image/png' });
    expect(await readFileView(root, 'dados.bin')).toMatchObject({ kind: 'binary' });
    expect((await readImage(root, 'img.png')).mime).toBe('image/png');
    await expect(readImage(root, 'README.md')).rejects.toMatchObject({ status: 415 });
  });

  it('busca rápida fora do git pula as pastas pesadas', async () => {
    const r = await walkFiles(root);
    expect(r.files).toContain('src/a.ts');
    expect(r.files.some((f) => f.startsWith('node_modules'))).toBe(false);
  });
});

describe('IDE: git', () => {
  const tmp = tempDir();
  const repo = join(tmp.dir, 'repo');
  const sala = join(repo, 'app'); // a sala pode ser uma subpasta do repositório
  let primeiro = '';
  beforeAll(() => {
    mkdirSync(join(sala, 'src'), { recursive: true });
    sh(repo, 'init', '-q', '-b', 'main');
    writeFileSync(join(sala, 'src', 'a.ts'), 'linha 1\nlinha 2\n');
    writeFileSync(join(sala, 'velho.txt'), 'vai sumir\n');
    writeFileSync(join(repo, 'fora-da-sala.txt'), 'x\n');
    sh(repo, 'add', '.');
    sh(repo, 'commit', '-q', '-m', 'primeiro');
    primeiro = sh(repo, 'rev-parse', 'HEAD').trim();
    writeFileSync(join(sala, 'src', 'a.ts'), 'linha 1\nlinha dois\nlinha 3\n');
    rmSync(join(sala, 'velho.txt'));
    writeFileSync(join(sala, 'novo.md'), '# novo\n');
    writeFileSync(join(repo, 'fora-da-sala.txt'), 'mudou\n');
  });
  afterAll(() => tmp.cleanup());

  it('status da sala: branch, mudanças relativas à sala, +/−', async () => {
    const st = await status(sala);
    if (!st.repo) throw new Error('devia ser repositório');
    expect(st.branch).toBe('main');
    expect(st.changes.map((c) => [c.path, c.kind])).toEqual([
      ['novo.md', 'untracked'],
      ['src/a.ts', 'modified'],
      ['velho.txt', 'deleted'],
    ]);
    expect(st.changes.find((c) => c.path === 'src/a.ts')).toMatchObject({ added: 2, removed: 1 });
    expect(await status(tmp.dir)).toEqual({ repo: false });
  });

  it('diff: último commit x disco; arquivo novo e apagado', async () => {
    expect(await diffSides(sala, 'src/a.ts')).toMatchObject({ kind: 'text', old: 'linha 1\nlinha 2\n', new: 'linha 1\nlinha dois\nlinha 3\n', oldLabel: 'HEAD' });
    expect(await diffSides(sala, 'novo.md')).toMatchObject({ kind: 'text', old: '', new: '# novo\n' });
    expect(await diffSides(sala, 'velho.txt')).toMatchObject({ kind: 'text', old: 'vai sumir\n', new: '' });
    await expect(diffSides(sala, '../fora-da-sala.txt')).rejects.toMatchObject({ status: 403 });
    await expect(diffSides(sala, 'src/a.ts', { ref: 'HEAD;rm -rf' })).rejects.toMatchObject({ status: 400 });
  });

  it('branches, commits e arquivos de um commit', async () => {
    sh(repo, 'branch', 'outra');
    const b = await branches(sala);
    expect(b.branches.map((x) => [x.name, x.current]).sort()).toEqual([['main', true], ['outra', false]]);
    expect(b.commits[0]).toMatchObject({ sha: primeiro, subject: 'primeiro' });
    const c = await commitFiles(sala, primeiro);
    expect(c.files.map((f) => [f.path, f.kind]).sort()).toEqual([['src/a.ts', 'added'], ['velho.txt', 'added']]);
    expect(await diffSides(sala, 'src/a.ts', { ref: primeiro })).toMatchObject({ kind: 'text', old: '', new: 'linha 1\nlinha 2\n' });
  });

  it('marca o que o .gitignore ignora', async () => {
    writeFileSync(join(sala, '.gitignore'), 'build/\n*.log\n');
    mkdirSync(join(sala, 'build'), { recursive: true });
    writeFileSync(join(sala, 'erro.log'), 'x');
    const ign = await ignorados(sala, ['build/', 'erro.log', 'src/a.ts', 'novo.md']);
    expect([...ign].sort()).toEqual(['build/', 'erro.log']);
    rmSync(join(sala, '.gitignore'));
    rmSync(join(sala, 'erro.log'));
    rmSync(join(sala, 'build'), { recursive: true });
  });

  it('busca rápida pelo git: rastreados e novos', async () => {
    expect((await listFiles(sala)).files.sort()).toEqual(['novo.md', 'src/a.ts']);
  });

  it('interpreta o porcelain v2 com renomeado', () => {
    const out = ['# branch.oid abcdef1234567890', '# branch.head feat/x', '# branch.upstream origin/feat/x', '# branch.ab +2 -1', '2 R. N... 100644 100644 100644 aaa bbb R100 novo nome.ts', 'velho.ts', '? solto.txt', ''].join('\0');
    expect(parseStatusV2(out)).toEqual({
      branch: 'feat/x',
      head: 'abcdef12',
      upstream: 'origin/feat/x',
      ahead: 2,
      behind: 1,
      changes: [
        { path: 'novo nome.ts', orig: 'velho.ts', x: 'R', y: '.', kind: 'renamed' },
        { path: 'solto.txt', x: '?', y: '?', kind: 'untracked' },
      ],
    });
    expect(parseNumstat(['3\t1\ta.ts', '-\t-\timg.png', '2\t0\t', 'velho.ts', 'novo.ts', ''].join('\0'))).toEqual(
      new Map([
        ['a.ts', { added: 3, removed: 1 }],
        ['novo.ts', { added: 2, removed: 0 }],
      ]),
    );
  });
});
