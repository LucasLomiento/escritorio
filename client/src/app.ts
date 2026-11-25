// O app do cliente: store (dados) -> mundo sem desenho (só a seleção) -> UI (painéis) + IDE no centro. Carregado por main.ts depois do dicionário do
// idioma ativo, porque vários módulos chamam tr() ao carregar.
import { loadAccess } from './net/access';
import { OfficeStore } from './net/store';
import { createHeadlessWorld } from './world/headless';
import { createUI } from './ui';
import { Ide } from './ide/ide';
import { aplicarZed, carregarZed, fundoDoApp } from './ide/zed';
// Visual minimalista (estilo Zed) por cima dos estilos herdados: precisa vir depois de ui/ e ide/.
import './ui/visual.css';
import { migrateLegacyKeys, safeLocalStorage } from './ui/prefs';
import { getLocale, tr } from '../../shared/i18n';

export function start(): void {
  // Antes de tudo: o mundo (carteiras) e a UI (preferências) leem o localStorage ao serem criados.
  migrateLegacyKeys(safeLocalStorage());

  // Idioma escolhido (shared/i18n): leitores de tela e o corretor do navegador seguem o atributo lang.
  document.documentElement.lang = getLocale();
  document.querySelector('meta[name="description"]')?.setAttribute(
    'content',
    tr('Escritório virtual em pixel art que mostra, em tempo real, o que seus agentes do Claude Code estão fazendo.'),
  );

  const params = new URLSearchParams(location.search);
  const store = new OfficeStore({ mock: params.has('mock') });
  const uiRoot = document.getElementById('ui') as HTMLElement;
  // Sem a vista de cima do prédio: o centro é a IDE do projeto escolhido na barra lateral.
  document.getElementById('world')?.remove();
  const world = createHeadlessWorld();
  const ide = new Ide(store, world, {
    abrirNoEditor: (room) =>
      void fetch('/api/ide/editor', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ room }) }),
  });
  createUI(uiRoot, store, world);
  // Dentro da raiz da interface (herda as cores e a área livre) e por baixo dos painéis.
  uiRoot.prepend(ide.el);
  // Barra de status única, como no Zed: a Atividade (cabeçalho do feed) à esquerda e o arquivo aberto à direita.
  const barra = document.createElement('footer');
  barra.className = 'barra-status';
  const cabFeed = uiRoot.querySelector('.ui-feed__head');
  if (cabFeed) barra.append(cabFeed);
  barra.append(ide.rodape);
  uiRoot.append(barra);
  // Com uma conta só, o selo da conta (a mesma letra em tudo) some das listas.
  const contas = () => uiRoot.classList.toggle('is-uma-conta', (store.snapshot?.accounts.length ?? 0) <= 1);
  store.on('snapshot', contas);
  // O visual do Zed desta máquina (tema, fontes); relido ao voltar para a janela (o tema pode ter mudado).
  const visual = (forcar = false) =>
    void carregarZed(forcar).then((v) => {
      fundoDoApp(v);
      if (v) aplicarZed(v, uiRoot);
    });
  visual();
  addEventListener('focus', () => visual(true));
  // O que esta página pode fazer (porta local ou remota com login) chega antes do primeiro snapshot (ou desiste em
  // poucos segundos e fica a regra de antes).
  if (store.mock) store.connect();
  else {
    void loadAccess().finally(() => store.connect());
    // Reconexão (servidor reiniciado, celular de volta do bloqueio): o acesso pode ter mudado, e o login pode ter
    // vencido (loadAccess leva à tela de entrada).
    let opened = false;
    store.on('connection', (state) => {
      if (state === 'open') {
        if (opened) void loadAccess();
        opened = true;
      } else if (state === 'closed' && opened) void loadAccess();
    });
  }

  // Facilita a depuração pelo console do navegador.
  Object.assign(window, { escritorio: { store, world, ide } });
}
