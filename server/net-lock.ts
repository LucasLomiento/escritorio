// Trava de rede (fork pessoal): o servidor do Escritório só conversa com o próprio computador.
//
// Toda conexão de saída passa por aqui antes de existir: TCP e TLS (net.Socket.prototype.connect, que é por onde o
// http, o https, o fetch e o WebSocket do Node acabam passando), o fetch e o WebSocket globais (para recusar já na
// chamada, com uma mensagem clara), UDP (dgram: nada de multicast/mDNS) e as consultas de DNS. Destino fora do
// loopback (127.0.0.0/8, ::1, localhost) é recusado e registrado no log uma vez por destino. Soquetes Unix
// (caminho de arquivo) continuam valendo.
//
// Não cobre os programas que o Escritório abre (claude, git, codex, whisper...): esses são as suas ferramentas e falam
// com quem já falavam (o Claude Code com a Anthropic, por exemplo). Cobre o próprio processo do servidor.
import dgram from 'node:dgram';
import dns from 'node:dns';
import net from 'node:net';
import { log } from './log';
import { tr } from '../shared/i18n';

const NOMES_LOCAIS = new Set(['localhost', 'ip6-localhost', 'ip6-loopback']);

/** O destino é este computador? Sem host conta como localhost (é o padrão do Node). */
export function isLocalHost(host: unknown): boolean {
  if (host === undefined || host === null || host === '') return true;
  if (typeof host !== 'string') return false;
  let h = host.trim().toLowerCase();
  if (h.startsWith('[') && h.endsWith(']')) h = h.slice(1, -1);
  if (h.endsWith('.')) h = h.slice(0, -1);
  if (NOMES_LOCAIS.has(h) || h.endsWith('.localhost')) return true;
  if (net.isIPv4(h)) return h.startsWith('127.');
  if (net.isIPv6(h)) return h === '::1' || /^::ffff:127\./.test(h);
  return false;
}

/** A URL aponta para este computador? URL inválida não passa. */
export function isLocalUrl(url: unknown): boolean {
  try {
    const u = url instanceof URL ? url : new URL(typeof url === 'string' ? url : (url as { url: string }).url);
    return isLocalHost(u.hostname);
  } catch {
    return false;
  }
}

const avisados = new Set<string>();
function recusado(oque: string): Error {
  if (!avisados.has(oque)) {
    avisados.add(oque);
    log.warn(tr('Trava de rede: bloqueado {0} (este Escritório não fala com nada fora do computador).', [oque]));
  }
  const err = new Error(`trava de rede: ${oque} bloqueado`) as NodeJS.ErrnoException;
  err.code = 'EESCRITORIOOFFLINE';
  return err;
}

type ConnectFn = (this: net.Socket, ...args: unknown[]) => net.Socket;

/** Liga a trava. Devolve uma função que desliga (para os testes). */
export function installNetLock(): () => void {
  const desfazer: Array<() => void> = [];
  const trocar = <T extends object, K extends keyof T>(obj: T, chave: K, novo: T[K]) => {
    const antigo = obj[chave];
    obj[chave] = novo;
    desfazer.push(() => {
      obj[chave] = antigo;
    });
  };

  // TCP/TLS: todo soquete passa por connect(). Destino de fora vira um erro assíncrono, como uma falha de rede.
  const connect = net.Socket.prototype.connect as unknown as ConnectFn;
  trocar(net.Socket.prototype, 'connect', function (this: net.Socket, ...args: unknown[]) {
    const primeiro = Array.isArray(args[0]) ? args[0][0] : args[0];
    let host: unknown;
    let porta: unknown;
    let caminho: unknown;
    if (primeiro && typeof primeiro === 'object') {
      ({ host, port: porta, path: caminho } = primeiro as { host?: unknown; port?: unknown; path?: unknown });
    } else if (typeof primeiro === 'string' && !/^\d+$/.test(primeiro)) {
      caminho = primeiro;
    } else {
      porta = primeiro;
      host = typeof args[1] === 'string' ? args[1] : undefined;
    }
    if (!caminho && !isLocalHost(host)) {
      const err = recusado(`conexão com ${String(host)}:${String(porta ?? '?')}`);
      process.nextTick(() => this.destroy(err));
      return this;
    }
    return connect.apply(this, args);
  } as unknown as net.Socket['connect']);

  // fetch e WebSocket globais: recusa na chamada.
  const fetchOriginal = globalThis.fetch;
  if (fetchOriginal) {
    trocar(globalThis, 'fetch', ((input: Parameters<typeof fetch>[0], init?: RequestInit) => {
      if (!isLocalUrl(input)) {
        const alvo = input instanceof URL ? input.href : typeof input === 'string' ? input : (input as Request).url;
        return Promise.reject(recusado(`fetch ${alvo}`));
      }
      return fetchOriginal(input, init);
    }) as typeof fetch);
  }
  const WsOriginal = (globalThis as { WebSocket?: typeof WebSocket }).WebSocket;
  if (WsOriginal) {
    class WebSocketLocal extends WsOriginal {
      constructor(url: string | URL, protocols?: string | string[]) {
        if (!isLocalUrl(url)) throw recusado(`WebSocket ${String(url)}`);
        super(url, protocols);
      }
    }
    trocar(globalThis as { WebSocket: typeof WebSocket }, 'WebSocket', WebSocketLocal as unknown as typeof WebSocket);
  }

  // UDP: só para o loopback (corta multicast e anúncio na rede, como o mDNS).
  const send = dgram.Socket.prototype.send as (...args: unknown[]) => void;
  trocar(dgram.Socket.prototype, 'send', function (this: dgram.Socket, ...args: unknown[]) {
    const host = args.find((a, i) => i > 0 && typeof a === 'string');
    if (!isLocalHost(host)) {
      const cb = args.find((a) => typeof a === 'function') as ((e: Error) => void) | undefined;
      const err = recusado(`UDP para ${String(host)}`);
      if (cb) process.nextTick(() => cb(err));
      return;
    }
    send.apply(this, args);
  } as unknown as dgram.Socket['send']);
  trocar(dgram.Socket.prototype, 'addMembership', function () {
    throw recusado('entrar em grupo multicast');
  } as unknown as dgram.Socket['addMembership']);

  // DNS: nada de perguntar nomes de fora (a pergunta em si já diria para onde se queria ir).
  const lookup = dns.lookup as (...args: unknown[]) => void;
  trocar(dns, 'lookup', function (hostname: unknown, ...resto: unknown[]) {
    if (!isLocalHost(hostname)) {
      const cb = resto.find((a) => typeof a === 'function') as ((e: Error) => void) | undefined;
      const err = recusado(`DNS de ${String(hostname)}`);
      if (cb) process.nextTick(() => cb(err));
      return;
    }
    lookup.call(dns, hostname, ...resto);
  } as unknown as typeof dns.lookup);
  const lookupP = dns.promises.lookup;
  trocar(dns.promises, 'lookup', ((hostname: string, ...resto: unknown[]) =>
    isLocalHost(hostname) ? (lookupP as (...a: unknown[]) => Promise<unknown>)(hostname, ...resto) : Promise.reject(recusado(`DNS de ${hostname}`))) as typeof dns.promises.lookup);
  for (const nome of ['resolve', 'resolve4', 'resolve6', 'resolveAny', 'resolveCname', 'resolveMx', 'resolveNs', 'resolveSrv', 'resolveTxt'] as const) {
    const fn = dns[nome] as unknown as (...a: unknown[]) => void;
    trocar(dns, nome, function (hostname: unknown, ...resto: unknown[]) {
      if (!isLocalHost(hostname)) {
        const cb = resto.find((a) => typeof a === 'function') as ((e: Error) => void) | undefined;
        const err = recusado(`DNS de ${String(hostname)}`);
        if (cb) process.nextTick(() => cb(err));
        return;
      }
      fn.call(dns, hostname, ...resto);
    } as never);
    const fnP = dns.promises[nome] as unknown as (...a: unknown[]) => Promise<unknown>;
    trocar(dns.promises, nome, ((hostname: string, ...resto: unknown[]) =>
      isLocalHost(hostname) ? fnP(hostname, ...resto) : Promise.reject(recusado(`DNS de ${hostname}`))) as never);
  }

  return () => {
    while (desfazer.length) desfazer.pop()!();
  };
}
