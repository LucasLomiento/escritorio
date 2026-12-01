#!/usr/bin/env node
// A tela do Claude Code, falsa, para testar o terminal do Escritório sem conta nem modelo: o que o Claude Code de
// verdade 2.1 usa no terminal (tela alternativa redesenhada inteira, ● ⎿ ✻, ferramentas resumidas, cores de 24 bits, links OSC 8, colagem entre colchetes, título OSC 0,
// atualização sincronizada, Shift+Tab, Esc, Ctrl+V de imagem, pedido de permissão com opções) e o mesmo registro de
// sessão e transcript do claude-falso.mjs. "permissão" no pedido abre a pergunta; "longo" escreve 60 linhas;
// "demorado" faz o turno durar 4 s.
import { appendFileSync, mkdirSync, rmSync, writeFileSync, readFileSync, existsSync } from 'node:fs';
import { randomUUID } from 'node:crypto';
import { join } from 'node:path';

const args = process.argv.slice(2);
const conf = process.env.CLAUDE_CONFIG_DIR || join(process.env.HOME, '.claude');
const cwd = process.cwd();
const ri = args.indexOf('--resume');
const fork = args.includes('--fork-session');
const ni = args.indexOf('-n');
const dd = args.indexOf('--');
let sessionId = ri >= 0 && !fork ? args[ri + 1] : process.env.CLAUDE_FALSO_SESSAO || randomUUID();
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
let temTitulo = existsSync(jsonl) && readFileSync(jsonl, 'utf8').includes('"ai-title"');
const sessFile = join(conf, 'sessions', `${process.pid}.json`);
const startedAt = Date.now();
function registro(status, waitingFor) {
  writeFileSync(sessFile, JSON.stringify({ pid: process.pid, sessionId, cwd, startedAt, version: '2.1.332', kind: 'interactive', entrypoint: 'cli', name: nome, status, ...(waitingFor ? { waitingFor } : {}), updatedAt: Date.now() }));
}
// antes de agora (ms): a conversa pronta do roteiro nasce com os horários espalhados para trás
let atraso = 0;
function linha(tipo, content) {
  const uuid = randomUUID();
  const msg = tipo === 'assistant' ? { id: `msg_${uuid.slice(0, 8)}`, type: 'message', role: 'assistant', model: 'claude-opus-5-5', content } : { role: 'user', content };
  appendFileSync(jsonl, JSON.stringify({ parentUuid: parent, isSidechain: false, type: tipo, message: msg, uuid, timestamp: new Date(Date.now() - atraso).toISOString(), cwd, sessionId, version: '2.1.332' }) + '\n');
  parent = uuid;
}
function titulo(t) {
  if (temTitulo) return;
  temTitulo = true;
  appendFileSync(jsonl, JSON.stringify({ type: 'ai-title', aiTitle: t, sessionId }) + '\n');
}

// ---------------------------------------------------------------- tela
const w = (s) => process.stdout.write(s);
const cor = (r, g, b) => `\x1b[38;2;${r};${g};${b}m`;
const fundo = (r, g, b) => `\x1b[48;2;${r};${g};${b}m`;
const R = '\x1b[0m';
const LARANJA = cor(215, 119, 87);
const CINZA = cor(153, 153, 153);
const VERDE = cor(78, 186, 101);
const AZUL = cor(87, 105, 247);
const link = (url, texto) => `\x1b]8;;${url}\x1b\\${texto}\x1b]8;;\x1b\\`;
const cols = () => process.stdout.columns || 100;
const MODOS = ['', `${cor(175, 135, 255)}⏵⏵ accept edits on${CINZA} (shift+tab to cycle)${R}`, `${cor(72, 150, 140)}⏸ plan mode on${CINZA} (shift+tab to cycle)${R}`];
let modo = 0;
let entrada = '';
let ocupado = false;
let perguntando = null;
let sair1 = 0;

function caixa(linhas, corBorda = CINZA) {
  const larg = Math.min(cols() - 2, 76);
  const out = [`${corBorda}╭${'─'.repeat(larg - 2)}╮${R}`];
  for (const l of linhas) {
    const visivel = l.replace(/\x1b\[[0-9;]*m/g, '').replace(/\x1b\]8;;[^\x1b]*\x1b\\/g, '');
    const falta = Math.max(0, larg - 4 - [...visivel].length);
    out.push(`${corBorda}│${R} ${l}${' '.repeat(falta)} ${corBorda}│${R}`);
  }
  out.push(`${corBorda}╰${'─'.repeat(larg - 2)}╯${R}`);
  return out;
}

// Como o Claude Code 2.1: tela alternativa, tudo redesenhado a cada mudança. Em cima, a conversa (o fim dela, ou mais
// acima com a roda do mouse, que chega como setas); embaixo, a parte viva (ferramenta rodando, "trabalhando…", a caixa
// de digitar entre réguas com o rodapé, ou a pergunta de permissão).
const historico = [];
let vivo = [];
let rolado = 0;
let cliques = 0;
const rows = () => process.stdout.rows || 30;
const escrever = (...ls) => historico.push(...ls);

function desenhar() {
  const regua = `${CINZA}${'─'.repeat(cols())}${R}`;
  const baixo = perguntando
    ? [...vivo]
    : [...vivo, ...(vivo.length ? [''] : []), regua, `${R}❯ ${entrada}\x1b[7m \x1b[27m`, regua, `  ${MODOS[modo] || `${CINZA}? for shortcuts${R}`}${cliques && !process.env.CLAUDE_FALSO_ROTEIRO ? `  ${CINZA}(${cliques} clique(s) recebido(s))${R}` : ''}`];
  const espaco = Math.max(0, rows() - baixo.length);
  rolado = Math.min(rolado, Math.max(0, historico.length - espaco));
  const fim = historico.length - rolado;
  const cima = historico.slice(Math.max(0, fim - espaco), fim);
  const linhas = [...cima, ...baixo].slice(0, rows());
  // a linha da tela (1 = a de cima) onde começa a parte de baixo: a pergunta acha a opção sob o mouse por ela
  inicioBaixo = cima.length + 1;
  // numa pergunta, o cursor fica no topo dela (como no Claude Code): as linhas em branco de baixo ficam fora da parte viva
  const cursor = perguntando ? `\x1b[${inicioBaixo};1H` : '';
  w('\x1b[?2026h\x1b[H\x1b[2J' + linhas.join('\r\n') + cursor + '\x1b[?2026l');
}
let inicioBaixo = 1;
// a pergunta aberta: recebe o mouse (linha da tela, apertou?) como o Claude Code, que marca a opção sob o ponteiro
let mousePergunta = null;

const esperar = (ms) => new Promise((r) => setTimeout(r, ms));
async function girar(texto, ms, extra = []) {
  const t0 = Date.now() - (ms > 1e9 ? 42_000 : 61_000);
  const glifos = ['·', '✢', '✳', '✶', '✻', '✽'];
  const fim = Date.now() + ms;
  let i = 0;
  while (Date.now() < fim && ocupado) {
    vivo = [...extra, ...(extra.length ? [''] : []), `${LARANJA}${glifos[i++ % glifos.length]} ${texto}…${R} ${CINZA}(${Math.floor((Date.now() - t0) / 1000)}s · ↓ 3.1k tokens · esc to interrupt)${R}`, `  ${CINZA}⎿  Tip: Press Shift+Enter to send a multi-line message${R}`];
    desenhar();
    await esperar(120);
  }
  vivo = [];
}

async function turno(texto) {
  ocupado = true;
  registro('busy');
  linha('user', texto);
  titulo(`Tarefa: ${texto.slice(0, 40)}`);
  w(`\x1b]0;✳ ${texto.slice(0, 30)}\x07`);
  escrever(`${fundo(55, 55, 55)}❯ ${texto}${' '.repeat(Math.max(0, cols() - 2 - texto.length))}${R}`, '');
  // "demorado" no pedido: um turno de 4 s, como uma resposta de verdade (o app amostra o estado a cada ~1 s)
  await girar('Pensando', texto.includes('demorado') ? 4000 : 900, [`${CINZA}●${R} Running 1 shell command…`, `  ${CINZA}⎿  $ npm test${R}`]);
  if (!ocupado) {
    escrever(`  ${CINZA}⎿  Interrupted · What should Claude do instead?${R}`, '');
    registro('idle');
    linha('user', [{ type: 'text', text: '[Request interrupted by user]' }]);
    desenhar();
    return;
  }
  linha('assistant', [{ type: 'tool_use', id: `toolu_${randomUUID().slice(0, 8)}`, name: 'Bash', input: { command: 'npm test', description: 'Roda os testes' } }]);
  escrever(`  ${CINZA}Ran ${'\x1b[1m'}1${R}${CINZA} shell command${R}`, '');
  if (texto.includes('pergunta')) {
    const reg = `${CINZA}${'─'.repeat(cols())}${R}`;
    const opcoes = ['Guardar um .tar.gz', 'Apagar de vez', 'Deixa rodando', 'Type something.'];
    let sel = 0;
    // o Claude Code deixa linhas em branco embaixo da pergunta: é o que desloca a parte viva no filtro
    const montar = () => {
      vivo = [reg, ` ☐ Código  ☐ Conversas  ${VERDE}✔ Submit${R} →`, '', ' O que faço com o código do app antigo?', ''];
      opcoes.forEach((o, i) => vivo.push(`${i === sel ? `${AZUL}❯ ` : '  '}${i + 1}. ${o}${R}`, `     ${CINZA}explicação da opção ${i + 1}${R}`));
      vivo.push(reg, '  5. Chat about this', '', ` ${CINZA}Enter to select · Tab/Arrow keys to navigate · Esc to cancel${R}`, '', '');
    };
    montar();
    registro('waiting', 'question');
    await new Promise((ok) => {
      perguntando = ok;
      mousePergunta = (linha, apertou) => {
        const i = Math.floor((linha - inicioBaixo - 5) / 2);
        if (linha - inicioBaixo < 5 || i >= opcoes.length) return;
        sel = i;
        montar();
        if (apertou) ok(String(i + 1));
        else desenhar();
      };
      desenhar();
    });
    mousePergunta = null;
    perguntando = null;
    vivo = [];
    registro('busy');
  }
  if (texto.includes('permiss')) {
    vivo = [`${VERDE}●${R} ${'\x1b[1m'}Bash${R}(rm -rf build)`, `${AZUL}${'─'.repeat(cols())}${R}`, ` \x1b[1mBash command${R}`, '', `   rm -rf build`, `   ${CINZA}Remove a pasta de build${R}`, '', ' Do you want to proceed?', ` ${AZUL}❯ 1. Yes${R}`, '   2. Yes, and don\'t ask again for rm commands', '   3. No, and tell Claude what to do differently (esc)', '', ` ${CINZA}Esc to cancel${R}`];
    registro('waiting', 'permission prompt');
    const r = await new Promise((ok) => {
      perguntando = ok;
      desenhar();
    });
    perguntando = null;
    vivo = [];
    registro('busy');
    linha('assistant', [{ type: 'tool_use', id: `toolu_${randomUUID().slice(0, 8)}`, name: 'Bash', input: { command: 'rm -rf build' } }]);
    escrever(`${VERDE}●${R} ${'\x1b[1m'}Bash${R}(rm -rf build)`, r === '3' ? `  ${CINZA}⎿  User rejected${R}` : `  ${CINZA}⎿${R}  (No content)`, '');
  }
  const resp = texto.includes('longo') ? Array.from({ length: 60 }, (_, i) => `Linha ${i + 1} de uma resposta comprida.`) : [`Recebi: “${texto.slice(0, 60)}”. Veja ${link(`file://${cwd}/src/main.rs`, 'src/main.rs:3')} e /etc/os-release.`];
  escrever(`● ${resp[0]}`, ...resp.slice(1).map((l) => `  ${l}`), '');
  linha('assistant', [{ type: 'text', text: resp.join('\n').replace(/\x1b\]8;;[^\x1b]*\x1b\\/g, '') }]);
  escrever(`${CINZA}✻ Cooked for 1s · done${R}`, '');
  ocupado = false;
  registro('idle');
  w('\x07');
  desenhar();
}

function tecla(s) {
  const sgr = /^\x1b\[<(\d+);\d+;(\d+)([Mm])/.exec(s);
  if (sgr && mousePergunta && (Number(sgr[1]) === 35 || (Number(sgr[1]) === 0 && sgr[3] === 'M'))) {
    // movimento sem botão (35) marca a opção; apertar o esquerdo (0) escolhe
    return mousePergunta(Number(sgr[2]), Number(sgr[1]) === 0);
  }
  if (perguntando) {
    if ('12345'.includes(s) && s.length === 1) perguntando(s);
    else if (s === '\r') perguntando('1');
    else if (s === '\x1b') perguntando('3');
    return;
  }
  if (s === '\x03') {
    if (Date.now() - sair1 < 1500) return fim();
    sair1 = Date.now();
    return;
  }
  if (s === '\x1b' || s === '\x1b[27u') {
    if (ocupado) ocupado = false;
    return;
  }
  if (s === '\x1b[Z') {
    modo = (modo + 1) % MODOS.length;
    return desenhar();
  }
  if (s === '\x16') {
    entrada += '[Image #1] ';
    return desenhar();
  }
  if (s.startsWith('\x1b[200~')) {
    const t = s.slice(6).replace(/\x1b\[201~$/, '');
    const n = t.split(/\r?\n/).length;
    entrada += n > 2 ? `[Pasted text #1 +${n} lines]` : t.replace(/\r?\n/g, ' ');
    return desenhar();
  }
  if (s === '\x1b[13;2u' || s === '\x1b\r') {
    entrada += '⏎';
    return desenhar();
  }
  if (s === '\r') {
    if (ocupado || !entrada.trim()) return;
    const t = entrada.replace(/⏎/g, '\n');
    entrada = '';
    void turno(t);
    return;
  }
  if (s === '\x7f') {
    entrada = [...entrada].slice(0, -1).join('');
    return desenhar();
  }
  if (sgr) {
    const b = Number(sgr[1]);
    if (b === 64) rolado += 3;
    else if (b === 65) rolado = Math.max(0, rolado - 3);
    else cliques += 1;
    return desenhar();
  }
  if (s === '\x1b[A' || s === '\x1bOA') {
    rolado += 1;
    return desenhar();
  }
  if (s === '\x1b[B' || s === '\x1bOB') {
    rolado = Math.max(0, rolado - 1);
    return desenhar();
  }
  if (s.startsWith('\x1b')) return;
  entrada += s.replace(/[\x00-\x1f]/g, '');
  desenhar();
}

function fim() {
  w('\x1b[?1006l\x1b[?1003l\x1b[?1002l\x1b[?1000l\x1b[?2004l\x1b[?1049l\r\n');
  rmSync(sessFile, { force: true });
  process.exit(0);
}
process.on('SIGTERM', fim);
process.on('SIGHUP', fim);

// o plugin escritorio-mensagens: a cada 2 s pergunta pela caixa de entrada da sessão, entrega e confirma
const fila = [];
const porta = process.env.ESCRITORIO_PORT;
if (porta) {
  const post = (rota, corpo) => fetch(`http://127.0.0.1:${porta}${rota}`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(corpo) }).then((r) => r.json());
  setInterval(async () => {
    try {
      const j = await post('/api/mod/inbox', { session: sessionId });
      const res = (j.messages ?? []).map((m) => (fila.push(m.text), { id: m.id, ok: true }));
      if (res.length) await post('/api/mod/inbox/ack', { session: sessionId, results: res });
    } catch {}
  }, 2000);
  setInterval(() => {
    if (!ocupado && !perguntando && fila.length) void turno(fila.shift());
  }, 300);
}

registro('idle');
if (process.stdin.isTTY) process.stdin.setRawMode(true);
process.stdin.setEncoding('utf8');
process.stdin.on('data', tecla);
w('\x1b[?1049h\x1b[?2004h\x1b[?1000h\x1b[?1002h\x1b[?1003h\x1b[?1006h\x1b]0;✳ Claude Code\x07');
escrever(...caixa([`${LARANJA}✻${R} Welcome to ${'\x1b[1m'}Claude Code${R}!`, '', `  ${CINZA}/help for help, /status for your current setup${R}`, '', `  ${CINZA}cwd: ${cwd}${R}`], LARANJA), '');
process.stdout.on('resize', desenhar);
const pedido = dd >= 0 ? args.slice(dd + 1).join(' ') : '';
// CLAUDE_FALSO_ROTEIRO=<arquivo.mjs>: uma conversa pronta (as fotos do README). O módulo recebe as cores e devolve
// { titulo, transcript: [[tipo, content]], historico: [linhas], ferramenta: [linhas], trabalhando, modo }; a tela fica
// trabalhando nela até alguém digitar.
const roteiro = process.env.CLAUDE_FALSO_ROTEIRO;
if (roteiro) {
  const { pathToFileURL } = await import('node:url');
  const r = (await import(pathToFileURL(roteiro).href)).default({ cor, fundo, R, LARANJA, CINZA, VERDE, AZUL, link, cols, cwd });
  historico.length = 0;
  r.transcript.forEach(([tipo, content], i) => {
    atraso = (r.transcript.length - i) * 22_000;
    linha(tipo, content);
  });
  atraso = 0;
  if (r.titulo) titulo(r.titulo);
  escrever(...r.historico);
  modo = r.modo ?? 0;
  w(`\x1b]0;✳ ${r.titulo ?? 'Claude Code'}\x07`);
  ocupado = true;
  registro('busy');
  void girar(r.trabalhando ?? 'Trabalhando', 1e12, r.ferramenta ?? []);
} else if (pedido.trim()) void turno(pedido);
else desenhar();
