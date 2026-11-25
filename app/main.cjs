// Janela do Escritório (Electron 43 do sistema): abre http://127.0.0.1:4747 como app, sem menu (todas as teclas vão
// para a página e para o terminal), com o teclado japonês (fcitx5) e uma segunda trava de rede: qualquer requisição da
// janela que não seja para este computador é cancelada. Se o servidor não estiver de pé, sobe com ~/.escritorio/iniciar.sh
// (ou pelo serviço do sistema, ou direto daqui com o padrão; separado da janela: fechar o app não derruba o servidor nem
// os terminais).
const { app, BrowserWindow, Menu, session, shell, dialog, ipcMain, clipboard, nativeImage } = require('electron');
const { spawn, spawnSync } = require('node:child_process');
const fs = require('node:fs');
const { pathToFileURL } = require('node:url');
const http = require('node:http');
const path = require('node:path');
const os = require('node:os');

const PORTA = Number(process.env.ESCRITORIO_PORT) || 4747;
const BASE = `http://127.0.0.1:${PORTA}`;
const ICONE = path.join(__dirname, '../client/public/assets/brand/icon-512.png');
const INICIAR = path.join(os.homedir(), '.escritorio/iniciar.sh');

app.setName('escritorio');
app.setDesktopName('escritorio.desktop');
// Testes: uma janela separada (outro perfil e outra trava de instância única), sem acordar o app que está aberto.
if (process.env.ESCRITORIO_DADOS_JANELA) app.setPath('userData', process.env.ESCRITORIO_DADOS_JANELA);
// Português por padrão (o idioma do sistema pode ser outro); a escolha em Configurações › Idioma continua valendo.
app.commandLine.appendSwitch('lang', 'pt-BR');
app.commandLine.appendSwitch('enable-wayland-ime');
app.commandLine.appendSwitch('wayland-text-input-version', '3');

if (!app.requestSingleInstanceLock()) {
  app.quit();
  process.exit(0);
}

const local = (u) => {
  try {
    const url = new URL(u);
    if (['devtools:', 'chrome-extension:', 'data:', 'blob:', 'about:'].includes(url.protocol)) return true;
    const h = url.hostname.replace(/^\[|\]$/g, '');
    return ['127.0.0.1', 'localhost', '::1'].includes(h) || h.endsWith('.localhost');
  } catch {
    return false;
  }
};

function servidorNoAr() {
  return new Promise((resolve) => {
    const req = http.get(`${BASE}/api/health`, { timeout: 800 }, (res) => {
      res.resume();
      resolve(res.statusCode === 200);
    });
    req.on('error', () => resolve(false));
    req.on('timeout', () => {
      req.destroy();
      resolve(false);
    });
  });
}

/**
 * Como subir o servidor: o ~/.escritorio/iniciar.sh de quem configurou (contas, idioma...); senão o serviço do
 * sistema, se estiver instalado; senão direto daqui, com o padrão (terminal interativo ligado, contas do Claude achadas
 * sozinhas) e o log em ~/.escritorio/servidor.log.
 */
function subirServidor() {
  const solto = { detached: true, stdio: 'ignore' };
  if (fs.existsSync(INICIAR)) return spawn(INICIAR, [], solto);
  const servico = spawnSync('systemctl', ['--user', 'cat', 'escritorio.service'], { stdio: 'ignore' });
  if (servico.status === 0) return spawn('systemctl', ['--user', 'start', 'escritorio.service'], solto);
  const raiz = path.join(__dirname, '..');
  const pasta = path.join(os.homedir(), '.escritorio');
  fs.mkdirSync(pasta, { recursive: true });
  const log = fs.openSync(path.join(pasta, 'servidor.log'), 'a');
  return spawn('node', [path.join(raiz, 'dist/server/index.js')], {
    cwd: raiz,
    detached: true,
    stdio: ['ignore', log, log],
    env: { ...process.env, ESCRITORIO_PTY: process.env.ESCRITORIO_PTY ?? '1', ESCRITORIO_LANG: process.env.ESCRITORIO_LANG ?? 'pt' },
  });
}

async function garantirServidor() {
  if (await servidorNoAr()) return true;
  if (!fs.existsSync(path.join(__dirname, '../dist/server/index.js'))) return false;
  const filho = subirServidor();
  filho.on('error', () => {});
  filho.unref();
  for (let i = 0; i < 75; i++) {
    await new Promise((r) => setTimeout(r, 200));
    if (await servidorNoAr()) return true;
  }
  return false;
}

let janela = null;

// ---------------------------------------------------------------- arquivos da IDE para outros programas
function lerJson(url) {
  return new Promise((resolve, reject) => {
    const req = http.get(url, { timeout: 3000 }, (res) => {
      let corpo = '';
      res.setEncoding('utf8');
      res.on('data', (c) => (corpo += c));
      res.on('end', () => {
        try {
          const j = JSON.parse(corpo);
          if (res.statusCode === 200) resolve(j);
          else reject(new Error(j.error || String(res.statusCode)));
        } catch (err) {
          reject(err);
        }
      });
    });
    req.on('error', reject);
    req.on('timeout', () => {
      req.destroy();
      reject(new Error('tempo esgotado'));
    });
  });
}

/** Caminhos reais pedidos pela página, conferidos pelo servidor: só o que existe dentro da pasta da sala. */
async function caminhosReais(pedido) {
  const room = typeof pedido?.room === 'string' ? pedido.room : '';
  const lista = Array.isArray(pedido?.paths) ? pedido.paths.filter((p) => typeof p === 'string').slice(0, 100) : [];
  const reais = await Promise.all(
    lista.map((p) =>
      lerJson(`${BASE}/api/ide/absoluto?room=${encodeURIComponent(room)}&path=${encodeURIComponent(p)}`)
        .then((j) => (typeof j.path === 'string' ? j.path : null))
        .catch(() => null),
    ),
  );
  return reais.filter(Boolean);
}

/** Só a página do Escritório, na janela do app, pode pedir. */
const daPagina = (e) => Boolean(janela) && e.sender === janela.webContents && local(e.senderFrame?.url ?? '');

let iconeDeArrasto = null;
const iconeArrasto = () => (iconeDeArrasto ??= nativeImage.createFromPath(ICONE).resize({ width: 32, height: 32 }));

/** Lista de arquivos na área de transferência. No Wayland, pelo wl-copy (não depende do foco da janela). */
function copiarLista(uris) {
  const texto = uris.join('\r\n') + '\r\n';
  const peloElectron = () => clipboard.writeBuffer('text/uri-list', Buffer.from(texto));
  if (!process.env.WAYLAND_DISPLAY) {
    peloElectron();
    return Promise.resolve();
  }
  return new Promise((resolve) => {
    const f = spawn('wl-copy', ['--type', 'text/uri-list'], { stdio: ['pipe', 'ignore', 'ignore'] });
    f.on('error', () => {
      peloElectron();
      resolve();
    });
    // o wl-copy fica servindo a área de transferência num processo próprio; este aqui sai logo
    f.on('exit', () => resolve());
    f.stdin.end(texto);
  });
}

ipcMain.on('ide:arrastar', async (e, pedido) => {
  if (!daPagina(e)) return;
  const arquivos = await caminhosReais(pedido);
  if (!arquivos.length) return;
  e.sender.startDrag({ file: arquivos[0], files: arquivos, icon: iconeArrasto() });
});

ipcMain.handle('ide:copiar', async (e, pedido) => {
  if (!daPagina(e)) return { ok: false };
  const arquivos = await caminhosReais(pedido);
  if (!arquivos.length) return { ok: false };
  await copiarLista(arquivos.map((a) => pathToFileURL(a).href));
  return { ok: true, n: arquivos.length };
});

ipcMain.handle('ide:mostrar', async (e, pedido) => {
  if (!daPagina(e)) return false;
  const [real] = await caminhosReais({ room: pedido?.room, paths: [pedido?.path] });
  if (!real) return false;
  shell.showItemInFolder(real);
  return true;
});

app.whenReady().then(async () => {
  Menu.setApplicationMenu(null);

  // Segunda trava de rede (a primeira está no servidor): a página só fala com este computador.
  const bloqueados = new Set();
  session.defaultSession.webRequest.onBeforeRequest({ urls: ['<all_urls>'] }, (det, cb) => {
    if (local(det.url)) return cb({});
    const host = (() => { try { return new URL(det.url).host; } catch { return det.url.slice(0, 60); } })();
    if (!bloqueados.has(host)) {
      bloqueados.add(host);
      console.warn(`[escritorio] trava de rede da janela: bloqueado ${host}`);
    }
    cb({ cancel: true });
  });
  // Permissões: só notificações, microfone (ditado) e área de transferência, e só da própria página.
  session.defaultSession.setPermissionRequestHandler((wc, perm, cb, det) => {
    cb(local(det.requestingUrl || wc.getURL()) && ['notifications', 'media', 'clipboard-read', 'clipboard-sanitized-write'].includes(perm));
  });

  janela = new BrowserWindow({
    width: 1600,
    height: 1000,
    minWidth: 900,
    minHeight: 560,
    title: 'Escritório',
    icon: ICONE,
    frame: false,
    // Transparente: o fundo é o do tema do Zed (com a transparência dele) e o Hyprland desfoca o que está atrás.
    transparent: true,
    backgroundColor: '#00000000',
    show: false,
    webPreferences: { contextIsolation: true, sandbox: true, spellcheck: false, preload: path.join(__dirname, 'preload.cjs') },
  });
  janela.once('ready-to-show', () => janela.show());
  janela.on('closed', () => {
    janela = null;
    app.quit();
  });

  // Links de fora nunca abrem dentro do app: vão para o navegador, e só com clique de quem usa.
  janela.webContents.setWindowOpenHandler(({ url }) => {
    if (/^https?:/i.test(url) && !local(url)) shell.openExternal(url);
    return { action: 'deny' };
  });
  janela.webContents.on('will-navigate', (e, url) => {
    if (!local(url)) {
      e.preventDefault();
      if (/^https?:/i.test(url)) shell.openExternal(url);
    }
  });
  // F12: DevTools (para depurar); F5/Ctrl+R recarregam só fora do terminal (a página decide o resto).
  janela.webContents.on('before-input-event', (e, input) => {
    if (input.type === 'keyDown' && input.key === 'F12') janela.webContents.toggleDevTools();
    if (input.type === 'keyDown' && input.key === 'F5') janela.webContents.reload();
  });

  if (await garantirServidor()) janela.loadURL(`${BASE}/?app=1`);
  else {
    const compilado = fs.existsSync(path.join(__dirname, '../dist/server/index.js'));
    await dialog.showMessageBox({
      type: 'error',
      title: 'Escritório',
      message: 'O servidor do Escritório não subiu.',
      detail: compilado ? `Veja ${path.join(os.homedir(), '.escritorio/servidor.log')}.` : `O Escritório ainda não foi compilado: rode ./instalar.sh na pasta ${path.join(__dirname, '..')}.`,
    });
    app.quit();
  }
});

app.on('second-instance', () => {
  if (!janela) return;
  if (janela.isMinimized()) janela.restore();
  janela.show();
  janela.focus();
});

app.on('window-all-closed', () => app.quit());
