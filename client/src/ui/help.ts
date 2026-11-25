// Ajuda ("?"): o que a barra lateral mostra, a IDE do centro, o terminal, os atalhos, a privacidade, contas e uso, e o
// Codex.
import type { AgentStatus } from '../../../shared/types';
import type { HelpSection } from './context';
import { h, iconButton, prefersReducedMotion } from './dom';
import { ICONS } from './icons';
import { STATUS_LABEL } from './model';
import { CODEX_LIVE_HINT } from './provider';
import { createUsageSetup, richText } from './usage';
import { createAccountChip, updateAccountChip } from './widgets';
import { tr } from '../../../shared/i18n';

const STATUS_HELP: [AgentStatus, string][] = [
  ['working', tr('Processando um pedido: lendo, editando, rodando comandos.')],
  ['waiting', tr('Precisa de você: uma permissão, uma pergunta ou uma escolha no terminal.')],
  ['shell', tr('Terminou o turno, mas deixou um comando rodando (testes, build…); o cronômetro mostra há quanto tempo.')],
  ['idle', tr('Terminou e espera a próxima instrução.')],
  ['done', tr('Subagente que concluiu e entregou o resultado.')],
  ['offline', tr('A sessão foi fechada.')],
];

const ICON_HELP: [string, string][] = [
  ['📨', tr('Recebeu um pedido')],
  ['💭', tr('Pensando')],
  ['📖', tr('Lendo arquivo')],
  ['🔎', tr('Buscando no código')],
  ['✏️', tr('Editando')],
  ['📝', tr('Escrevendo arquivo')],
  ['💻', tr('Comando no terminal')],
  ['⏳', tr('Esperando um shell')],
  ['🧪', tr('Rodando testes')],
  ['🌐', tr('Pesquisando na web')],
  ['🗒️', tr('Organizando tarefas')],
  ['👥', tr('Chamando subagentes')],
  ['✋', tr('Precisa de você')],
  ['✅', tr('Concluiu')],
  ['❌', tr('Shell falhou')],
  ['⚠️', tr('Algo deu errado')],
];

const CODEX_HELP: string[] = [
  tr('Cada projeto aberto no Codex (no terminal ou no app) vira uma sala: a mesma do Claude Code naquela pasta, e os dois dividem a sala.'),
  tr('Os agentes do Codex têm o chip da conta vazado (só a borda na cor da conta) e o selo CODEX na etiqueta e nos detalhes.'),
  tr('{0} Sem os hooks, o escritório lê os arquivos de sessão do Codex: cada passo aparece quando termina.', [CODEX_LIVE_HINT]),
  tr('Aprovar pelo escritório: no Codex, a aprovação só aparece no terminal depois que você responder aqui ou o prazo acabar (alguns segundos). Não há “não perguntar de novo” nem “interromper”, e recusar pede um motivo.'),
  tr('Mensagens: entram na fila da sessão e viram o próximo prompt quando o Codex terminar o que está fazendo (até ~10 s). Com o Escritório no Docker, deixe `npm run codex:bridge` rodando; no modo Node funciona sozinho.'),
  tr('Perguntas do Codex são respondidas no próprio Codex.'),
  tr('Uso: vem dos arquivos de sessão do Codex, sem instalar nada, e só se renova enquanto alguma sessão roda (por isso o cartão mostra a idade, ex.: “há 12 min”). “sem cota” quer dizer sem cota nem créditos para usar agora.'),
  tr('Meu dia: o Codex conta tokens, mas não grava custo.'),
];

const INTRO =
  tr('À esquerda, cada projeto é uma sala e cada sessão do Claude Code é um personagem, com o que está fazendo agora e os subagentes logo abaixo. ') +
  tr('No centro, os arquivos do projeto escolhido; à direita, os detalhes da sala ou do agente. Tudo roda neste computador.');

const IDE_HELP: string[] = [
  tr('Clique numa sala ou num agente para abrir o projeto dele no centro.'),
  tr('Arquivos: a árvore do projeto. Amarelo mudou, verde é novo, riscado em vermelho foi apagado; pastas com alteração ganham um ponto.'),
  tr('Alterações: o que mudou desde o último commit, com as linhas a mais e a menos. Clique para ver o diff, lado a lado ou numa coluna só (botão no canto das abas).'),
  tr('Histórico: os branches e os commits recentes. Clique num commit para ver os arquivos dele e o diff de cada um.'),
  tr('Ctrl+P busca um arquivo pelo nome; dentro de um arquivo, Ctrl+F procura no texto.'),
  tr('Para mandar um arquivo para outro programa (Slack, gerenciador de arquivos), arraste da árvore para lá, ou selecione e use Ctrl+C e cole no outro programa. Ctrl+clique e Shift+clique selecionam vários; o botão direito tem Copiar caminho e Mostrar na pasta.'),
  tr('A IDE só lê: para editar, o botão Zed abre a pasta no editor. Ela se atualiza sozinha quando um agente mexe nos arquivos.'),
];

const TERMINAL_HELP: string[] = [
  tr('Nos detalhes de uma sala, “Nova sessão” abre um Claude Code novo na pasta e “Continuar conversa” retoma a última conversa dela.'),
  tr('Nos detalhes de um agente, “Abrir terminal” (ou a tecla T) mostra o terminal. Nas sessões abertas aqui, ele é o Claude Code de verdade: dá para digitar e responder.'),
  tr('Sessão aberta em outro terminal: “Assumir daqui” fecha a sessão lá e continua a mesma conversa aqui.'),
  tr('As teclas são as do foot: Shift+Enter quebra a linha, Ctrl+Shift+C e Ctrl+Shift+V (ou Ctrl+Insert e Shift+Insert) copiam e colam, Esc interrompe o Claude.'),
  tr('Fechar a janela do terminal não encerra a sessão; “Encerrar” encerra (a conversa fica salva).'),
  tr('Solte um arquivo no terminal (do gerenciador de arquivos ou da árvore) para mandar o caminho ao Claude; imagem vai anexada.'),
  tr('No editor, selecione linhas e use Ctrl+> (ou o botão direito, Mandar para o terminal) para escrever a menção do trecho no terminal da sessão do projeto.'),
  tr('Reiniciar o servidor do Escritório não fecha os terminais abertos aqui: eles voltam sozinhos, com a tela.'),
  tr('No terminal interativo, um caminho de arquivo ou pasta do projeto (relativo, completo ou com :linha) vira link: clique para abrir na IDE, já na linha.'),
  tr('Nas sessões abertas aqui, a conversa (Tudo / Só prompts / Sem ferramentas) tem embaixo a caixa de digitar do próprio Claude Code: o menu do / e do @, Shift+Tab para trocar o modo e os pedidos de permissão. Telas cheias do Claude (como /config) ocupam a janela enquanto estiverem abertas.'),
];

const PRIVACY_HELP: string[] = [
  tr('O servidor só aceita conexões deste computador (127.0.0.1).'),
  tr('Duas travas de rede, uma no servidor e outra na janela, recusam qualquer conexão para fora do computador e registram no log.'),
  tr('Sem conta, login, telemetria ou consulta de versão. A IDE só lê e não sai da pasta da sala.'),
];

const SHORTCUTS: [string[], string][] = [
  [['/'], tr('Buscar agente, projeto ou conta')],
  [['T'], tr('Abrir ou fechar o terminal do agente selecionado')],
  [['Ctrl+P'], tr('Buscar um arquivo do projeto aberto no centro')],
  [['Ctrl+F'], tr('Buscar no arquivo aberto ou, com o terminal em foco, na conversa')],
  [['Alt+Z'], tr('Ligar ou desligar a quebra de linha do editor')],
  [['Ctrl+>'], tr('Mandar o trecho selecionado no editor para o terminal da sessão')],
  [['P'], tr('Ir até o próximo pedido de permissão ou pergunta')],
  [['M'], tr('Meu dia: para onde foi o tempo (trabalhando, esperando você...)')],
  [['Esc'], tr('Fechar a busca do terminal, depois o terminal; depois, a gaveta e a seleção')],
  [['['], tr('Mostrar ou ocultar o painel lateral')],
  [[']'], tr('Mostrar ou ocultar o feed de atividade')],
  [['?'], tr('Abrir esta ajuda')],
];

function keys(list: string[]): HTMLElement {
  return h('span', { class: 'ui-keys' }, ...list.map((k) => h('kbd', { class: 'ui-kbd', text: k })));
}

function lista(itens: string[]): HTMLElement {
  return h('ul', { class: 'ui-help__list' }, ...itens.map((text) => h('li', { text })));
}

export class HelpDialog {
  readonly el: HTMLDialogElement;
  private sections = new Map<HelpSection, HTMLElement>();

  constructor() {
    const close = iconButton(ICONS.close, tr('Fechar ajuda'), () => this.el.close(), 'ui-icon-btn--sm');
    const statusList = h(
      'ul',
      { class: 'ui-legend' },
      ...STATUS_HELP.map(([s, text]) =>
        h('li', {}, h('span', { class: `ui-status-dot is-${s}`, attrs: { 'aria-hidden': 'true' } }), h('strong', { text: STATUS_LABEL[s] }), h('span', { text })),
      ),
    );
    const iconList = h(
      'ul',
      { class: 'ui-icon-legend' },
      ...ICON_HELP.map(([icon, text]) => h('li', {}, h('span', { class: 'ui-icon-legend__icon', text: icon, attrs: { 'aria-hidden': 'true' } }), h('span', { text }))),
    );
    const shortcuts = h('dl', { class: 'ui-shortcuts' }, ...SHORTCUTS.flatMap(([k, text]) => [h('dt', {}, keys(k)), h('dd', { text })]));

    this.el = h(
      'dialog',
      { class: 'ui-dialog ui-help', attrs: { 'aria-labelledby': 'ui-help-title' } },
      h('div', { class: 'ui-dialog__head' }, h('h2', { text: tr('Como usar o Escritório'), attrs: { id: 'ui-help-title' } }), close),
      h(
        'div',
        { class: 'ui-dialog__body' },
        h('section', { class: 'ui-help__intro' }, h('p', { text: INTRO })),
        h('section', {}, h('h3', { text: tr('Status dos agentes') }), statusList),
        h('section', {}, h('h3', { text: tr('Atividades') }), iconList),
        h('section', {}, h('h3', { text: tr('Arquivos do projeto') }), lista(IDE_HELP)),
        h('section', {}, h('h3', { text: tr('Terminal') }), lista(TERMINAL_HELP)),
        h('section', {}, h('h3', { text: tr('Atalhos') }), shortcuts),
        h('section', {}, h('h3', { text: tr('Privacidade') }), lista(PRIVACY_HELP)),
        this.usageSection(),
        this.codexSection(),
      ),
    );
    // Clique no fundo (fora do conteúdo) fecha.
    this.el.addEventListener('click', (e) => {
      if (e.target === this.el) this.el.close();
    });
  }

  open(section?: HelpSection): void {
    if (!this.el.open) this.el.showModal();
    const target = section ? this.sections.get(section) : undefined;
    if (!target) return;
    // Rola até a seção pedida e a destaca por um instante.
    requestAnimationFrame(() => {
      target.scrollIntoView({ block: 'start', behavior: prefersReducedMotion() ? 'auto' : 'smooth' });
      target.classList.remove('is-highlight');
      void target.offsetWidth;
      target.classList.add('is-highlight');
      const heading = target.querySelector<HTMLElement>('h3');
      heading?.focus({ preventScroll: true });
    });
  }

  private usageSection(): HTMLElement {
    const el = h(
      'section',
      { class: 'ui-help__usage', attrs: { 'aria-labelledby': 'ui-help-usage' } },
      h('h3', { text: tr('Contas e uso'), tabIndex: -1, attrs: { id: 'ui-help-usage' } }),
      h(
        'ul',
        { class: 'ui-help__list' },
        h('li', { text: tr('O chip colorido com a letra (C, D…) mostra de qual conta do Claude Code é cada agente: cada atalho de terminal usa uma pasta de configuração diferente.') }),
        h('li', {}, accountSample('C', '#f08a3c'), tr(' Conta do Claude Code · '), accountSample('X', '#a77bf3', true), tr(' Conta do Codex (chip vazado, com o selo CODEX onde há espaço).')),
        h('li', {
          text: tr('No topo, cada conta mostra o uso da sessão de 5 horas e da semana. O ↻ indica quando cada limite reinicia (contagem regressiva se faltar menos de um dia). Verde abaixo de 50%, âmbar até 80% e vermelho a partir daí.'),
        }),
        h('li', { text: tr('Números antigos ficam acinzentados com a idade ao lado (ex.: “há 3 h”); uma janela que já reiniciou desde a leitura mostra “—” e “renovada”.') }),
      ),
      h('p', { class: 'ui-help__lead', text: tr('Para ver o uso de uma conta (“sem dados de uso”), em ordem de preferência:') }),
      createUsageSetup(),
    );
    this.sections.set('usage', el);
    return el;
  }

  /** O Codex no escritório (o "Como funciona" do cartão de uso de uma conta do Codex abre aqui). */
  private codexSection(): HTMLElement {
    const el = h(
      'section',
      { class: 'ui-help__usage', attrs: { 'aria-labelledby': 'ui-help-codex' } },
      h('h3', { text: 'Codex', tabIndex: -1, attrs: { id: 'ui-help-codex' } }),
      h('ul', { class: 'ui-help__list' }, ...CODEX_HELP.map((text) => h('li', {}, ...richText(text)))),
    );
    this.sections.set('codex', el);
    return el;
  }

  get isOpen(): boolean {
    return this.el.open;
  }
}

/** Um chip de conta de exemplo (legenda). */
function accountSample(short: string, color: string, codex = false): HTMLElement {
  const chip = createAccountChip('sm');
  updateAccountChip(chip, { id: short, short, name: codex ? 'Codex' : tr('Conta {0}', [short]), color, configDir: '', sessions: 0, usageStatus: 'disabled', ...(codex ? { provider: 'codex' as const } : {}) });
  chip.setAttribute('aria-hidden', 'true');
  return chip;
}
