#!/usr/bin/env node
// Uma API da Anthropic falsa, local, para rodar o Claude Code DE VERDADE sem conta e sem rede: ela responde com uma
// conversa pronta (o roteiro), em streaming, e o Claude Code desenha a tela dele como sempre (respostas com tabelas e
// código, o plano para aprovar, as perguntas, a lista de tarefas, os pedidos de permissão). Serve para ver no Escritório
// a tela real do Claude e a conversa filtrada lida do transcript que ele grava.
//
//   node ferramentas/api-falsa.mjs <porta> <roteiro.mjs>
//
// O roteiro exporta `turnos`: [{ gatilho: /regex do pedido/, passos: [[blocos], [blocos], ...] }]. Cada passo é uma
// resposta do modelo (os blocos: { type: 'text', text }, { type: 'thinking', thinking }, { type: 'tool_use', name,
// input }); depois de uma ferramenta, o Claude Code manda o resultado e a API responde o passo seguinte. O primeiro
// turno cujo gatilho casa com o último pedido vale; sem nenhum, o último turno do roteiro.
//
// Quem chama é o ferramentas/demo/rodar.sh (CLAUDE_REAL=1), num namespace de rede só com o loopback.
import { createServer } from 'node:http';
import { pathToFileURL } from 'node:url';

const [porta, arquivo] = process.argv.slice(2);
const { turnos, ritmo = { letras: 48, ms: 25 } } = await import(pathToFileURL(arquivo).href);
const espera = (ms) => new Promise((r) => setTimeout(r, ms));

/** O texto de uma mensagem do usuário (sem os resultados de ferramenta e sem os lembretes do sistema). */
function textoDoUsuario(m) {
  if (typeof m.content === 'string') return m.content;
  return (m.content || [])
    .filter((b) => b.type === 'text' && !b.text.startsWith('<system-reminder>'))
    .map((b) => b.text)
    .join('\n');
}

/** O passo da conversa: o turno pelo último pedido, e quantas respostas já vieram depois dele. */
function passo(msgs) {
  let i = msgs.length - 1;
  while (i >= 0 && !(msgs[i].role === 'user' && textoDoUsuario(msgs[i]).trim() && !(msgs[i].content || []).some?.((b) => b.type === 'tool_result'))) i--;
  const pedido = i >= 0 ? textoDoUsuario(msgs[i]) : '';
  const depois = msgs.slice(i + 1).filter((m) => m.role === 'assistant').length;
  const turno = turnos.find((t) => t.gatilho && t.gatilho.test(pedido)) || turnos[turnos.length - 1];
  return turno.passos[depois] || [{ type: 'text', text: 'Pronto.' }];
}

let n = 0;
function sse(res, evento, dados) {
  res.write(`event: ${evento}\ndata: ${JSON.stringify({ type: evento, ...dados })}\n\n`);
}

async function responder(res, blocos, modelo, stream) {
  const id = `msg_falsa_${++n}`;
  const comFerramenta = blocos.some((b) => b.type === 'tool_use');
  const finais = blocos.map((b, i) => (b.type === 'tool_use' ? { ...b, id: b.id || `toolu_falsa_${n}_${i}` } : b));
  const uso = { input_tokens: 1200, output_tokens: 0, cache_read_input_tokens: 18000, cache_creation_input_tokens: 0 };
  if (!stream) {
    res.writeHead(200, { 'content-type': 'application/json' });
    res.end(JSON.stringify({ id, type: 'message', role: 'assistant', model: modelo, content: finais, stop_reason: comFerramenta ? 'tool_use' : 'end_turn', stop_sequence: null, usage: { ...uso, output_tokens: 50 } }));
    return;
  }
  res.writeHead(200, { 'content-type': 'text/event-stream', 'cache-control': 'no-cache', connection: 'keep-alive' });
  sse(res, 'message_start', { message: { id, type: 'message', role: 'assistant', model: modelo, content: [], stop_reason: null, stop_sequence: null, usage: uso } });
  let saida = 0;
  for (const [i, b] of finais.entries()) {
    if (b.type === 'text') {
      sse(res, 'content_block_start', { index: i, content_block: { type: 'text', text: '' } });
      for (let k = 0; k < b.text.length; k += ritmo.letras) {
        sse(res, 'content_block_delta', { index: i, delta: { type: 'text_delta', text: b.text.slice(k, k + ritmo.letras) } });
        await espera(ritmo.ms);
      }
    } else if (b.type === 'thinking') {
      sse(res, 'content_block_start', { index: i, content_block: { type: 'thinking', thinking: '', signature: '' } });
      sse(res, 'content_block_delta', { index: i, delta: { type: 'thinking_delta', thinking: b.thinking } });
      await espera(b.ms ?? 600);
      sse(res, 'content_block_delta', { index: i, delta: { type: 'signature_delta', signature: 'assinatura-falsa' } });
    } else if (b.type === 'tool_use') {
      sse(res, 'content_block_start', { index: i, content_block: { type: 'tool_use', id: b.id, name: b.name, input: {} } });
      sse(res, 'content_block_delta', { index: i, delta: { type: 'input_json_delta', partial_json: JSON.stringify(b.input) } });
      await espera(150);
    }
    sse(res, 'content_block_stop', { index: i });
    saida += 40;
  }
  sse(res, 'message_delta', { delta: { stop_reason: comFerramenta ? 'tool_use' : 'end_turn', stop_sequence: null }, usage: { output_tokens: saida } });
  sse(res, 'message_stop', {});
  res.end();
}

createServer((req, res) => {
  let corpo = '';
  req.on('data', (c) => (corpo += c));
  req.on('end', async () => {
    const url = req.url || '';
    if (req.method === 'POST' && url.startsWith('/v1/messages/count_tokens')) {
      res.writeHead(200, { 'content-type': 'application/json' });
      return res.end('{"input_tokens":1200}');
    }
    if (req.method === 'POST' && url.startsWith('/v1/messages')) {
      let b = {};
      try {
        b = JSON.parse(corpo);
      } catch {}
      const nomes = new Set((b.tools || []).map((t) => t.name));
      const principal = nomes.has('Bash');
      // as chamadas de lado (título, resumo, prefixo de comando): uma resposta curta
      let blocos = principal ? passo(b.messages || []) : [{ type: 'text', text: 'Conversa de teste' }];
      // o arquivo do plano (o modo de planejar diz onde); `opcional` = só se o Claude Code oferecer a ferramenta (umas
      // ferramentas, como a do plano, não vêm na lista: ele carrega quando precisa)
      const plano = /create your plan at (\S+?) using|plan file already exists at (\S+?)\./.exec(corpo);
      const caminho = plano ? plano[1] || plano[2] : null;
      blocos = blocos
        .filter((x) => x.type !== 'tool_use' || ((!x.opcional || nomes.has(x.name)) && (caminho || !JSON.stringify(x.input).includes('$PLANO'))))
        .map(({ opcional, ...x }) => x)
        .map((x) => (x.type === 'tool_use' && caminho ? { ...x, input: JSON.parse(JSON.stringify(x.input).replaceAll('$PLANO', caminho)) } : x));
      if (!blocos.length) blocos = [{ type: 'text', text: 'Seguindo.' }];
      return responder(res, blocos, b.model || 'claude-opus-5-5', !!b.stream).catch(() => res.end());
    }
    res.writeHead(200, { 'content-type': 'application/json' });
    res.end('{}');
  });
}).listen(Number(porta), '127.0.0.1');
