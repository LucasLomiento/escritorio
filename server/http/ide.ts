// Rotas da IDE (só leitura): GET /api/ide/*. Todas partem de uma sala do escritório (`room` = id da sala) e só
// enxergam a pasta dela. A trava (servidor só local + Host local + nada pela porta remota) é conferida em app.ts,
// antes de chegar aqui, como a do terminal.
import type { IncomingMessage, ServerResponse } from 'node:http';
import { tr } from '../../shared/i18n';
import { branches, commitFiles, diffSides, ignorados, isRepo, listFiles, status } from '../ide/git';
import { IdeError, listDir, readFileView, readImage, resolveInside, walkFiles } from '../ide/workspace';
import { stat } from 'node:fs/promises';
import { spawn } from 'node:child_process';
import { readJson, sendJson } from './app';

export interface IdeDeps {
  /** Pasta do projeto de uma sala existente; undefined se a sala não existe. */
  roomPath: (roomId: string) => string | undefined;
}

export function createIdeRoutes(deps: IdeDeps): (req: IncomingMessage, res: ServerResponse, url: URL) => void {
  const pastaDa = (url: URL): string => {
    const room = url.searchParams.get('room');
    const path = room ? deps.roomPath(room) : undefined;
    if (!path) throw new IdeError(404, tr('sala desconhecida'));
    return path;
  };

  const rotas: Record<string, (url: URL, res: ServerResponse) => Promise<void>> = {
    '/api/ide/tree': async (url, res) => {
      const cwd = pastaDa(url);
      const r = await listDir(cwd, url.searchParams.get('dir') ?? '');
      if (await isRepo(cwd)) {
        const ign = await ignorados(cwd, r.entries.map((e) => (e.type === 'dir' ? `${e.path}/` : e.path)));
        for (const e of r.entries) if (ign.has(e.path) || ign.has(`${e.path}/`)) e.ignored = true;
      }
      sendJson(res, 200, r);
    },
    '/api/ide/file': async (url, res) => sendJson(res, 200, await readFileView(pastaDa(url), url.searchParams.get('path'))),
    '/api/ide/files': async (url, res) => {
      const cwd = pastaDa(url);
      const st = await status(cwd);
      sendJson(res, 200, st.repo ? await listFiles(cwd) : await walkFiles(cwd));
    },
    // Caminho real de um arquivo ou pasta da sala, para a janela do app arrastar ou copiar o arquivo para outro programa
    // (Slack, gerenciador de arquivos). Só aceita o que resolveInside aceita: nada fora da pasta da sala.
    '/api/ide/absoluto': async (url, res) => {
      const { real } = await resolveInside(pastaDa(url), url.searchParams.get('path'));
      const st = await stat(real);
      sendJson(res, 200, { path: real, type: st.isDirectory() ? 'dir' : 'file' });
    },
    '/api/ide/git': async (url, res) => sendJson(res, 200, await status(pastaDa(url))),
    '/api/ide/diff': async (url, res) =>
      sendJson(res, 200, await diffSides(pastaDa(url), url.searchParams.get('path'), { ref: url.searchParams.get('ref') ?? undefined, orig: url.searchParams.get('orig') ?? undefined })),
    '/api/ide/branches': async (url, res) => sendJson(res, 200, await branches(pastaDa(url))),
    '/api/ide/commit': async (url, res) => sendJson(res, 200, await commitFiles(pastaDa(url), url.searchParams.get('ref'))),
    '/api/ide/raw': async (url, res) => {
      const img = await readImage(pastaDa(url), url.searchParams.get('path'));
      // SVG pode ter script: mesmo aberto direto na aba, nada roda (sandbox); nunca adivinhar o tipo.
      res.writeHead(200, {
        'Content-Type': img.mime,
        'Content-Length': img.data.length,
        'Cache-Control': 'no-store',
        'X-Content-Type-Options': 'nosniff',
        'Content-Security-Policy': "sandbox; default-src 'none'; style-src 'unsafe-inline'; img-src data:",
      });
      res.end(img.data);
    },
  };

  return (req, res, url) => {
    if (url.pathname === '/api/ide/editor') {
      // Abre a pasta da sala no editor (Zed). Só pastas de sala; o resto do pedido é ignorado.
      readJson(req)
        .then((body) => {
          const room = (body as { room?: unknown } | null)?.room;
          const path = typeof room === 'string' ? deps.roomPath(room) : undefined;
          if (!path) return sendJson(res, 404, { error: tr('sala desconhecida') });
          const editor = process.env.ESCRITORIO_EDITOR?.trim() || 'zeditor';
          const filho = spawn(editor, [path], { detached: true, stdio: 'ignore' });
          filho.on('error', () => {});
          filho.unref();
          sendJson(res, 200, { ok: true });
        })
        .catch(() => sendJson(res, 400, { error: tr('pedido inválido') }));
      return;
    }
    const rota = rotas[url.pathname];
    if (!rota) return sendJson(res, 404, { error: tr('rota desconhecida') });
    rota(url, res).catch((err: unknown) => {
      if (res.headersSent) return void res.destroy();
      if (err instanceof IdeError) sendJson(res, err.status, { error: err.message });
      else sendJson(res, 500, { error: tr('erro ao ler o projeto: {0}', [err instanceof Error ? err.message.split('\n')[0].slice(0, 200) : String(err)]) });
    });
  };
}
