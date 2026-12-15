#!/usr/bin/env node
// "Claude Code" falso para testar o Escritório: fala o modo estruturado (stream-json), registra a sessão em
// <CLAUDE_CONFIG_DIR>/sessions/<pid>.json e escreve o transcript como o de verdade (com ai-title). Nunca chama modelo.
// FAKE_EXTERNO=1: sessão "de fora" (sem conversa pelo stdin): escreve um prompt e o título e fica parada.
import { appendFileSync, mkdirSync, rmSync, writeFileSync, readFileSync, existsSync } from 'node:fs';
import { randomUUID } from 'node:crypto';
import { join } from 'node:path';
import { createInterface } from 'node:readline';

const args = process.argv.slice(2);
const conf = process.env.CLAUDE_CONFIG_DIR;
const cwd = process.cwd();
const ri = args.indexOf('--resume');
const fork = args.includes('--fork-session');
const ni = args.indexOf('-n');
let sessionId = ri >= 0 && !fork ? args[ri + 1] : randomUUID();
const nome = ni >= 0 ? args[ni + 1] : `teste-${sessionId.slice(0, 4)}`;
const projDir = join(conf, 'projects', cwd.replace(/[^a-zA-Z0-9]/g, '-'));
mkdirSync(projDir, { recursive: true });
mkdirSync(join(conf, 'sessions'), { recursive: true });
const jsonl = join(projDir, `${sessionId}.jsonl`);
if (ri >= 0 && fork) {
  const orig = join(projDir, `${args[ri + 1]}.jsonl`);
  if (existsSync(orig)) writeFileSync(jsonl, readFileSync(orig, 'utf8').replaceAll(args[ri + 1], sessionId));
}
let parent = null;
let modo = 'default';
let modelo = 'claude-opus-5-5';
let temTitulo = existsSync(jsonl) && readFileSync(jsonl, 'utf8').includes('"ai-title"');
const sessFile = join(conf, 'sessions', `${process.pid}.json`);
const startedAt = Date.now();
function registro(status, waitingFor) {
  writeFileSync(sessFile, JSON.stringify({ pid: process.pid, sessionId, cwd, startedAt, version: '2.1.332', kind: 'interactive', entrypoint: 'sdk-cli', name: nome, status, ...(waitingFor ? { waitingFor } : {}), updatedAt: Date.now() }));
}
const out = (o) => process.stdout.write(JSON.stringify(o) + '\n');
function linha(tipo, content, extra = {}) {
  const uuid = extra.uuid ?? randomUUID();
  const msg = tipo === 'assistant' ? { id: extra.msgId ?? `msg_${uuid.slice(0, 8)}`, type: 'message', role: 'assistant', model: modelo, content } : { role: 'user', content };
  const { msgId, ...resto } = extra;
  appendFileSync(jsonl, JSON.stringify({ parentUuid: parent, isSidechain: false, type: tipo, message: msg, uuid, timestamp: new Date().toISOString(), cwd, sessionId, version: '2.1.332', ...resto }) + '\n');
  parent = uuid;
  return { uuid, msg };
}
function titulo(t) {
  if (temTitulo) return;
  temTitulo = true;
  appendFileSync(jsonl, JSON.stringify({ type: 'ai-title', aiTitle: t, sessionId }) + '\n');
}
const esperar = (ms) => new Promise((r) => setTimeout(r, ms));
const sair = () => {
  rmSync(sessFile, { force: true });
  process.exit(0);
};
process.on('SIGTERM', sair);
process.on('SIGHUP', sair);
process.on('SIGINT', sair);

if (process.env.FAKE_EXTERNO === '1') {
  const st = process.env.FAKE_STATUS || 'idle';
  linha('user', process.env.FAKE_PROMPT || 'conserte o build');
  titulo(process.env.FAKE_TITULO || 'Sessão de fora');
  if (st === 'busy') {
    const { uuid, msg } = linha('assistant', [{ type: 'tool_use', id: 'toolu_x1', name: 'Bash', input: { command: 'npm run build', description: 'Build' } }]);
    void uuid; void msg;
  }
  registro(st, st === 'waiting' ? 'permission prompt' : undefined);
  setInterval(() => registro(st, st === 'waiting' ? 'permission prompt' : undefined), 5000);
} else {
  registro('idle');
}

let interrompido = false;
let ocupado = false;
const fila = [];
const pendentes = new Map();
function pedir(tool, input, suggestions = []) {
  const id = randomUUID();
  registro('waiting', 'permission prompt');
  out({ type: 'control_request', request_id: id, request: { subtype: 'can_use_tool', tool_name: tool, display_name: tool, input, tool_use_id: `toolu_${id.slice(0, 8)}`, permission_suggestions: suggestions } });
  return new Promise((ok) => pendentes.set(id, ok)).finally(() => registro('busy'));
}
async function falar(texto, ms = 35) {
  const msgId = `msg_${randomUUID().slice(0, 8)}`;
  out({ type: 'stream_event', event: { type: 'message_start', message: { id: msgId } }, session_id: sessionId });
  out({ type: 'stream_event', event: { type: 'content_block_start', index: 0, content_block: { type: 'thinking' } }, session_id: sessionId });
  await esperar(400);
  out({ type: 'system', subtype: 'thinking_tokens', estimated_tokens: 180, session_id: sessionId });
  out({ type: 'stream_event', event: { type: 'content_block_start', index: 1, content_block: { type: 'text' } }, session_id: sessionId });
  for (const p of texto.match(/[\s\S]{1,9}/g) ?? []) {
    if (interrompido) return false;
    out({ type: 'stream_event', event: { type: 'content_block_delta', index: 1, delta: { type: 'text_delta', text: p } }, session_id: sessionId });
    await esperar(ms);
  }
  const { uuid, msg } = linha('assistant', [{ type: 'text', text: texto }], { msgId });
  out({ type: 'assistant', message: msg, parent_tool_use_id: null, session_id: sessionId, uuid });
  out({ type: 'stream_event', event: { type: 'message_stop' }, session_id: sessionId });
  return true;
}
async function ferramenta(nome, input, resultado) {
  const id = `toolu_${randomUUID().slice(0, 8)}`;
  const { uuid, msg } = linha('assistant', [{ type: 'tool_use', id, name: nome, input }]);
  out({ type: 'assistant', message: msg, parent_tool_use_id: null, session_id: sessionId, uuid });
  return { id, fim: (res = resultado) => {
    const r = linha('user', [{ type: 'tool_result', tool_use_id: id, content: res }]);
    out({ type: 'user', message: r.msg, parent_tool_use_id: null, session_id: sessionId, uuid: r.uuid });
  } };
}
async function turno({ texto, uuid }) {
  ocupado = true;
  interrompido = false;
  registro('busy');
  out({ type: 'system', subtype: 'init', session_id: sessionId, model: modelo, permissionMode: modo, cwd, slash_commands: ['compact', 'context', 'review'] });
  out({ type: 'system', subtype: 'status', status: 'requesting', session_id: sessionId });
  // O replay usa o uuid enviado pelo Office. O diário precisa dele para não repor a mensagem na fila ao reabrir.
  const u = linha('user', texto, uuid ? { uuid } : {});
  out({ type: 'user', message: { role: 'user', content: [{ type: 'text', text: texto }] }, session_id: sessionId, parent_tool_use_id: null, uuid: u.uuid, timestamp: new Date().toISOString(), isReplay: true });
  titulo(process.env.FAKE_TITULO || `Tarefa: ${texto.slice(0, 40)}`);
  const t = texto.toLowerCase();
  if (t.startsWith('/context')) {
    out({ type: 'assistant', message: { id: randomUUID(), model: '<synthetic>', role: 'assistant', content: [{ type: 'text', text: '## Context Usage\n\n**Tokens:** 30.9k / 1m (3%)' }] }, session_id: sessionId, uuid: randomUUID() });
  } else if (t.includes('permiss')) {
    await falar('Vou rodar os testes do projeto para conferir.');
    const f = await ferramenta('Bash', { command: 'npm test -- --run', description: 'Rodar os testes' }, '✓ 42 testes passaram');
    const r = await pedir('Bash', { command: 'npm test -- --run', description: 'Rodar os testes' }, [{ type: 'addRules', rules: [{ toolName: 'Bash', ruleContent: 'npm test:*' }], behavior: 'allow', destination: 'localSettings' }]);
    if (r.behavior === 'allow') {
      await esperar(800);
      f.fim();
      await falar('Os **42 testes** passaram. Nada para corrigir.');
    } else await falar(`Entendido, não rodei. (${r.message ?? 'recusado'})`);
  } else if (t.includes('pergunta')) {
    await falar('Antes de começar, preciso de duas decisões suas.');
    const questions = [
      { question: 'Quem vê as telas novas do CRM?', header: 'Quem vê', multiSelect: false, options: [{ label: 'Todos que entram (Recomendado)', description: 'Qualquer pessoa logada' }, { label: 'Só administradores', description: 'Restrito ao papel admin' }] },
      { question: 'Quais seções entram no menu?', header: 'Menu', multiSelect: true, options: [{ label: 'Negócios' }, { label: 'Pessoas' }, { label: 'Atividades' }] },
    ];
    const f = await ferramenta('AskUserQuestion', { questions }, 'ok');
    const r = await pedir('AskUserQuestion', { questions });
    const ans = r.updatedInput?.answers ?? {};
    f.fim(`User has answered your questions: ${Object.entries(ans).map(([q, a]) => `"${q}"="${a}"`).join(', ')}. You can now continue with the user's answers in mind.`);
    await falar(`Anotado:\n\n${Object.entries(ans).map(([q, a]) => `- **${q}** ${a}`).join('\n') || '(sem resposta)'}`);
  } else if (t.includes('plano')) {
    const plan = '## Plano: etapa 3 do CRM\n\n1. Criar as rotas `/crm/negocios` e `/crm/pessoas` (só leitura)\n2. Ligar a busca ao Supabase com RLS\n3. Pôr a seção **CRM** no menu';
    const f = await ferramenta('ExitPlanMode', { plan }, 'ok');
    const r = await pedir('ExitPlanMode', { plan }, [{ type: 'setMode', mode: 'acceptEdits', destination: 'session' }]);
    f.fim();
    await falar(r.behavior === 'allow' ? 'Plano aprovado. Começando pelas rotas.' : `Vou ajustar o plano: ${r.message ?? ''}`);
  } else if (t.includes('tarefas')) {
    const f = await ferramenta('TodoWrite', { todos: [{ content: 'Criar rotas', status: 'completed', activeForm: 'Criando rotas' }, { content: 'Ligar a busca', status: 'in_progress', activeForm: 'Ligando a busca' }, { content: 'Pôr no menu', status: 'pending', activeForm: 'Pondo no menu' }] }, 'Todos have been modified successfully.');
    f.fim();
    await falar('Lista de tarefas atualizada.');
  } else if (t.includes('longo')) {
    const ok = await falar(Array.from({ length: 30 }, (_, i) => `Linha ${i + 1} de uma resposta comprida.`).join('\n\n'), 60);
    if (!ok) linha('user', [{ type: 'text', text: '[Request interrupted by user]' }]);
  } else {
    await falar(`Recebi: “${texto.slice(0, 80)}”. Uma **resposta de teste** com \`código\` e uma lista:\n\n- primeiro\n- segundo`);
  }
  out({ type: 'result', subtype: 'success', is_error: false, session_id: sessionId, num_turns: 1, usage: { input_tokens: 4, cache_read_input_tokens: 61000, cache_creation_input_tokens: 2000, iterations: [{ input_tokens: 2, cache_read_input_tokens: 64000, cache_creation_input_tokens: 600 }] }, modelUsage: { [modelo]: { contextWindow: 200000 } } });
  ocupado = false;
  registro('idle');
  if (fila.length) setTimeout(() => turno(fila.shift()), 50);
}
createInterface({ input: process.stdin }).on('line', (l) => {
  let m;
  try { m = JSON.parse(l); } catch { return; }
  if (m.type === 'control_request') {
    const r = m.request ?? {};
    if (r.subtype === 'initialize') {
      out({ type: 'control_response', response: { subtype: 'success', request_id: m.request_id, response: { commands: [{ name: 'compact', description: 'Compacta a conversa' }, { name: 'context', description: 'Mostra o uso do contexto' }], models: [{ value: 'default', displayName: 'Default (recommended)' }, { value: 'opus', displayName: 'Opus 5.5' }, { value: 'haiku', displayName: 'Haiku 5.5' }], current_permission_mode: modo } } });
      out({ type: 'system', subtype: 'init', session_id: sessionId, model: modelo, permissionMode: modo, cwd, slash_commands: ['compact', 'context'] });
    } else if (r.subtype === 'interrupt') {
      interrompido = true;
      out({ type: 'control_response', response: { subtype: 'success', request_id: m.request_id, response: { still_queued: [] } } });
    } else if (r.subtype === 'set_permission_mode') {
      modo = r.mode;
      out({ type: 'control_response', response: { subtype: 'success', request_id: m.request_id, response: { mode: modo } } });
      out({ type: 'system', subtype: 'status', status: null, permissionMode: modo, session_id: sessionId });
    } else if (r.subtype === 'set_model') {
      modelo = r.model;
      out({ type: 'control_response', response: { subtype: 'success', request_id: m.request_id, response: {} } });
    }
  } else if (m.type === 'control_response') {
    const ok = pendentes.get(m.response?.request_id);
    pendentes.delete(m.response?.request_id);
    ok?.(m.response?.response ?? {});
  } else if (m.type === 'user') {
    const content = m.message?.content;
    const texto = Array.isArray(content) ? content.filter((b) => b.type === 'text').map((b) => b.text).join('\n') : String(content ?? '');
    const pedido = { texto, uuid: m.uuid };
    if (ocupado) fila.push(pedido);
    else void turno(pedido);
  }
}).on('close', () => {
  if (process.env.FAKE_EXTERNO !== '1') sair();
});
