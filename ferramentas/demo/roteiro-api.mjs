// A conversa que a API falsa (ferramentas/api-falsa.mjs) dá ao Claude Code de verdade: um pouco de cada coisa que o
// Claude escreve (títulos, tabelas, listas aninhadas, código com linha comprida, citação, régua, link, caminho, emoji),
// o plano para aprovar, as perguntas e uma resposta bem longa. O pedido escolhe o turno:
//   "plano" → o plano (ligue o modo de planejar antes: Shift+Tab)   "pergunta" → duas perguntas
//   "longa" → uma resposta de 200 linhas   qualquer outro → a resposta com todos os formatos
// "$PLANO" nas entradas vira o caminho do arquivo do plano que o Claude Code dá no modo de planejar.

const t = (...linhas) => ({ type: 'text', text: linhas.join('\n') });
const pensa = (thinking) => ({ type: 'thinking', thinking });
const usa = (name, input, opcional = false) => ({ type: 'tool_use', name, input, opcional });

const FORMATOS = t(
  '## Resumo do checkout',
  '',
  'O checkout tem **dois provedores** (`cartao` e `boleto`), os dois seguindo a interface `PaymentProvider` de `src/checkout/tipos.ts`. O *Pix* entra do mesmo jeito, sem mexer no carrinho.',
  '',
  '| Provedor | Arquivo | Confirmação | Observação |',
  '|---|---|:---:|---|',
  '| Cartão de crédito | `src/checkout/cartao.ts` | na hora | parcela em até 12x sem juros acima de R$ 300, com a taxa do gateway repassada |',
  '| Boleto | `src/checkout/boleto.ts` | até 3 dias úteis | vence em 3 dias |',
  '| **Pix** (novo) | `src/checkout/pix.ts` | webhook | ainda não existe |',
  '',
  '### O que muda',
  '',
  '1. Criar `src/checkout/pix.ts`',
  '   - gera o QR code com o payload EMV',
  '   - guarda o `txid` na cobrança',
  '     - o `txid` tem 26 a 35 caracteres',
  '2. Rota do webhook em `src/api/webhooks/pix.ts`',
  '   1. valida a assinatura',
  '   2. marca a cobrança como paga',
  '3. Testes para os dois',
  '',
  '> Atenção: o gateway de teste não manda o webhook sozinho.',
  '> Para testar, use o `curl` abaixo.',
  '',
  '```bash',
  'curl -X POST http://localhost:4000/webhooks/pix -H \'content-type: application/json\' -d \'{"txid":"E12345678202612011200abcdefghijk","valor":19990,"status":"CONCLUIDA","pagador":{"nome":"Ana Souza"}}\'',
  '```',
  '',
  '```ts',
  'export const pix: PaymentProvider = {',
  "  nome: 'Pix',",
  '  async criar(pedidoId, valor) {',
  "    const r = await gateway.post('/cobrancas', { pedidoId, valor, metodo: 'pix', expiracaoSegundos: 3600 })",
  "    return { id: r.id, valor, status: 'pendente' }",
  '  },',
  '}',
  '```',
  '',
  '---',
  '',
  '- [x] Ler o checkout',
  '- [ ] Escrever o provedor',
  '',
  'Doc do Banco Central: https://www.bcb.gov.br/estabilidadefinanceira/pix-regulamento-manual-de-padroes-para-iniciacao-do-pix-versao-final',
  'Caminho comprido: `/home/ana/projetos/loja-virtual/src/checkout/provedores/internacionais/estados-unidos/cartao.ts`',
  'Sem espaço: aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',
  'Emoji e acento: ✅ ⚠️ 🚀 — ação, pão, coração.',
);

const PLANO = [
  '# Pagamento com Pix no checkout',
  '',
  '## Contexto',
  '',
  'O checkout aceita cartão e boleto pelo `PaymentProvider`. O pedido é aceitar **Pix**: QR code na tela e confirmação pelo webhook do gateway.',
  '',
  '## Mudanças',
  '',
  '| Arquivo | O que muda |',
  '|---|---|',
  '| `src/checkout/pix.ts` | provedor novo (cria a cobrança e o QR code) |',
  '| `src/checkout/index.ts` | entra na lista de provedores |',
  '| `src/api/webhooks/pix.ts` | rota nova: valida a assinatura e marca como paga |',
  '| `tests/pix.test.ts` | testes do provedor e do webhook |',
  '',
  '## Passos',
  '',
  '1. Provedor `pix` seguindo o `cartao.ts`',
  '2. Webhook com a assinatura HMAC do gateway',
  '   - recusa sem assinatura (401)',
  '   - responde 204 quando dá certo',
  '3. Tela do QR code no checkout',
  '',
  '## Verificação',
  '',
  '```bash',
  'npm test -- checkout pix',
  'curl -X POST localhost:4000/webhooks/pix -d @tests/fixtures/pix-pago.json',
  '```',
].join('\n');

export const ritmo = { letras: 40, ms: 20 };

export const turnos = [
  {
    gatilho: /plano/i,
    passos: [
      [pensa('Preciso ver o checkout antes de planejar.'), t('Vou olhar como o checkout está montado.'), usa('Read', { file_path: 'src/checkout/index.ts' })],
      [t('Escrevi o plano.'), usa('Write', { file_path: '$PLANO', content: PLANO })],
      [usa('ExitPlanMode', { plan: PLANO })],
      [t('Plano aprovado. Começando pelo provedor.'), usa('TodoWrite', { todos: [
        { content: 'Provedor Pix', status: 'in_progress', activeForm: 'Escrevendo o provedor Pix' },
        { content: 'Webhook', status: 'pending', activeForm: 'Escrevendo o webhook' },
        { content: 'Tela do QR code', status: 'pending', activeForm: 'Montando a tela do QR code' },
      ] }, true)],
      [t('Pronto: o plano está aprovado e a lista de tarefas montada. Sigo com o provedor quando você mandar.')],
    ],
  },
  {
    gatilho: /pergunta/i,
    passos: [
      [t('Antes de seguir, duas perguntas.'), usa('AskUserQuestion', { questions: [
        { question: 'Qual gateway de pagamento uso para o Pix?', header: 'Gateway', multiSelect: false, options: [
          { label: 'O atual', description: 'o mesmo do cartão e do boleto, sem contrato novo' },
          { label: 'Mercado Pago', description: 'taxa menor, mas pede outra conta' },
        ] },
        { question: 'Quais telas mostram o QR code?', header: 'Telas', multiSelect: true, options: [
          { label: 'Checkout', description: 'logo depois de escolher Pix' },
          { label: 'Meus pedidos', description: 'para pagar depois' },
          { label: 'Email', description: 'o QR code vai no email do pedido' },
        ] },
      ] })],
      [t('Anotado. Sigo com essas escolhas.')],
    ],
  },
  {
    gatilho: /longa/i,
    passos: [[t('Segue a lista completa dos pedidos de teste:', '', ...Array.from({ length: 200 }, (_, i) => `${i + 1}. Pedido #${1000 + i}: ${['Caneca', 'Vaso', 'Quadro', 'Almofada'][i % 4]} — R$ ${(19.9 + i).toFixed(2)}`))]],
  },
  {
    gatilho: null,
    passos: [
      [pensa('Vou ler o checkout e listar os arquivos.'), t('Vou ver como o checkout está montado hoje.'), usa('Read', { file_path: 'src/checkout/index.ts' })],
      [usa('Bash', { command: 'ls src/checkout && wc -l src/checkout/*.ts', description: 'Lista os arquivos do checkout' })],
      [FORMATOS],
    ],
  },
];
