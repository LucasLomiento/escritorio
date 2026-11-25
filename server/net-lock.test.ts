import dgram from 'node:dgram';
import dns from 'node:dns';
import http from 'node:http';
import net, { type AddressInfo } from 'node:net';
import tls from 'node:tls';
import { afterAll, beforeAll, describe, expect, it } from 'vitest';
import { setQuiet } from './log';
import { installNetLock, isLocalHost, isLocalUrl } from './net-lock';

setQuiet(true);

describe('trava de rede: quem conta como este computador', () => {
  it('loopback sim, o resto não', () => {
    for (const h of [undefined, '', 'localhost', 'LOCALHOST.', 'app.localhost', '127.0.0.1', '127.8.9.10', '::1', '[::1]', '::ffff:127.0.0.1']) {
      expect(isLocalHost(h), String(h)).toBe(true);
    }
    for (const h of ['world.invalid', 'api.github.com', '192.168.1.3', '10.0.0.1', '0.0.0.0', '::', '1.1.1.1', 'localhost.evil.com', '224.0.0.251']) {
      expect(isLocalHost(h), h).toBe(false);
    }
    expect(isLocalUrl('http://127.0.0.1:4747/api/health')).toBe(true);
    expect(isLocalUrl('https://api.github.com/repos/x/y')).toBe(false);
    expect(isLocalUrl('nada')).toBe(false);
  });
});

describe('trava de rede: ligada', () => {
  let desligar: () => void;
  let servidor: http.Server;
  let porta: number;

  beforeAll(async () => {
    servidor = http.createServer((_req, res) => res.end('oi'));
    await new Promise<void>((r) => servidor.listen(0, '127.0.0.1', r));
    porta = (servidor.address() as AddressInfo).port;
    desligar = installNetLock();
  });
  afterAll(() => {
    desligar();
    servidor.close();
  });

  it('fetch para fora é recusado; para o computador funciona', async () => {
    await expect(fetch('https://api.github.com/repos/marmottajr/escritorio/releases/latest')).rejects.toThrow(/trava de rede/);
    await expect(fetch(new URL('https://world.invalid/v1/health'))).rejects.toThrow(/trava de rede/);
    const r = await fetch(`http://127.0.0.1:${porta}/`);
    expect(await r.text()).toBe('oi');
  });

  it('TCP, TLS e http.request para fora dão erro de rede, sem sair', async () => {
    const erroDe = (s: net.Socket | http.ClientRequest) => new Promise<Error>((resolve) => s.once('error', resolve));
    expect((await erroDe(net.connect({ host: '1.1.1.1', port: 80 }))).message).toMatch(/trava de rede/);
    expect((await erroDe(net.connect(443, 'example.com'))).message).toMatch(/trava de rede/);
    expect((await erroDe(tls.connect({ host: 'world.invalid', port: 443 }))).message).toMatch(/trava de rede/);
    expect((await erroDe(http.get('http://example.com/'))).message).toMatch(/trava de rede/);
    // e para o próprio computador continua funcionando
    const ok = await new Promise<string>((resolve, reject) => {
      http.get(`http://127.0.0.1:${porta}/`, (res) => {
        let b = '';
        res.on('data', (c) => (b += c));
        res.on('end', () => resolve(b));
      }).on('error', reject);
    });
    expect(ok).toBe('oi');
  });

  it('WebSocket para fora é recusado na hora', () => {
    expect(() => new WebSocket('wss://world.invalid/v1/socket')).toThrow(/trava de rede/);
  });

  it('DNS de nomes de fora é recusado', async () => {
    await expect(dns.promises.lookup('api.github.com')).rejects.toThrow(/trava de rede/);
    await expect(new Promise((resolve, reject) => dns.lookup('world.invalid', (e, a) => (e ? reject(e) : resolve(a))))).rejects.toThrow(/trava de rede/);
    await expect(dns.promises.resolve4('world.invalid')).rejects.toThrow(/trava de rede/);
  });

  it('UDP de multicast (mDNS) não sai', async () => {
    const s = dgram.createSocket('udp4');
    const err = await new Promise<Error | null>((resolve) => s.send(Buffer.from('x'), 5353, '224.0.0.251', (e) => resolve(e ?? null)));
    expect(err?.message).toMatch(/trava de rede/);
    expect(() => s.addMembership('224.0.0.251')).toThrow(/trava de rede/);
    s.close();
  });
});
