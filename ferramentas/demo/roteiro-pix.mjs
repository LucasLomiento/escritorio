// A conversa da foto principal do README: o Claude no meio de um trabalho (Pix no checkout da loja-virtual).
// Lido por ferramentas/claude-tui-falso.mjs com CLAUDE_FALSO_ROTEIRO.
export default function ({ cor, fundo, R, CINZA, VERDE }) {
  const B = '\x1b[1m';
  const mais = fundo(28, 66, 38);
  const menos = fundo(86, 32, 38);
  const pedido = 'adiciona pagamento com Pix no checkout: QR code na tela e confirmação pelo webhook';
  const t = (id, name, input) => ({ type: 'tool_use', id, name, input });
  const res = (id, content) => [{ type: 'tool_result', tool_use_id: id, content }];
  return {
    titulo: 'Pagamento com Pix no checkout',
    modo: 1,
    trabalhando: 'Conferindo os testes',
    transcript: [
      ['user', pedido],
      ['assistant', [{ type: 'text', text: 'Vou ver como o checkout está montado hoje.' }]],
      ['assistant', [t('toolu_p1', 'Read', { file_path: 'src/checkout/index.ts' }), t('toolu_p2', 'Read', { file_path: 'src/checkout/cartao.ts' }), t('toolu_p3', 'Read', { file_path: 'src/checkout/tipos.ts' })]],
      ['user', res('toolu_p1', 'export const provedores = [cartao, boleto]')],
      ['user', res('toolu_p2', 'export const cartao: PaymentProvider = { … }')],
      ['user', res('toolu_p3', 'export interface PaymentProvider { … }')],
      ['assistant', [{ type: 'text', text: 'O checkout já tem um `PaymentProvider` para cartão e boleto. Vou seguir o mesmo padrão para o Pix:\n\n1. `src/checkout/pix.ts`: cria a cobrança e o QR code\n2. `src/api/webhooks/pix.ts`: confirma o pagamento e libera o pedido\n3. testes para os dois' }]],
      ['assistant', [t('toolu_p4', 'Write', { file_path: 'src/checkout/pix.ts', content: '// …' })]],
      ['user', res('toolu_p4', 'File created successfully at: src/checkout/pix.ts')],
      ['assistant', [t('toolu_p5', 'Edit', { file_path: 'src/checkout/index.ts', old_string: 'export const provedores = [cartao, boleto]', new_string: 'export const provedores = [cartao, boleto, pix]' })]],
      ['user', res('toolu_p5', 'The file src/checkout/index.ts has been updated.')],
      ['assistant', [t('toolu_p6', 'Write', { file_path: 'src/api/webhooks/pix.ts', content: '// …' })]],
      ['user', res('toolu_p6', 'File created successfully at: src/api/webhooks/pix.ts')],
      ['assistant', [t('toolu_p7', 'Bash', { command: 'npm test -- checkout', description: 'Roda os testes do checkout' })]],
    ],
    historico: [
      `${fundo(55, 55, 55)}❯ ${pedido} ${R}`,
      '',
      `● Vou ver como o checkout está montado hoje.`,
      '',
      `  ${CINZA}Read ${B}3${R}${CINZA} files (ctrl+o to expand)${R}`,
      '',
      `● O checkout já tem um ${cor(175, 135, 255)}PaymentProvider${R} para cartão e boleto. Vou seguir o mesmo`,
      `  padrão para o Pix:`,
      '',
      `  1. ${cor(175, 135, 255)}src/checkout/pix.ts${R}: cria a cobrança e o QR code`,
      `  2. ${cor(175, 135, 255)}src/api/webhooks/pix.ts${R}: confirma o pagamento e libera o pedido`,
      `  3. testes para os dois`,
      '',
      `${VERDE}●${R} ${B}Write${R}(src/checkout/pix.ts)`,
      `  ${CINZA}⎿${R}  Wrote ${B}52${R} lines to ${B}src/checkout/pix.ts${R}`,
      `     ${CINZA} 1${R} import { PaymentProvider, Cobranca } from './tipos'`,
      `     ${CINZA} 2${R} import { gerarQrCode } from '../util/qrcode'`,
      `     ${CINZA}… +50 lines (ctrl+o to expand)${R}`,
      '',
      `${VERDE}●${R} ${B}Update${R}(src/checkout/index.ts)`,
      `  ${CINZA}⎿${R}  Updated ${B}src/checkout/index.ts${R} with ${B}2${R} additions and ${B}1${R} removal`,
      `     ${CINZA} 3${R}   import { cartao } from './cartao'`,
      `     ${CINZA} 4${R}   import { boleto } from './boleto'`,
      `     ${mais}${CINZA} 5${R}${mais} + import { pix } from './pix'                          ${R}`,
      `     ${CINZA} 6${R}`,
      `     ${menos}${CINZA} 7${R}${menos} - export const provedores = [cartao, boleto]          ${R}`,
      `     ${mais}${CINZA} 7${R}${mais} + export const provedores = [cartao, boleto, pix]     ${R}`,
      '',
    ],
    ferramenta: [`${CINZA}●${R} ${B}Bash${R}(npm test -- checkout)`, `  ${CINZA}⎿  Running…${R}`],
  };
}
