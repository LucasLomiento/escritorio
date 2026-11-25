import { describe, expect, it } from 'vitest';
import { setQuiet } from '../log';
import { NameStore } from './names';
import { DONE_GRACE_MS, Office, OFFLINE_GRACE_MS } from './office';
import { parsePinnedRooms, type PinnedRoom } from './pinned-rooms';

setQuiet(true);

function makeOffice(pinnedRooms: PinnedRoom[]) {
  let clock = 1_000_000;
  const office = new Office({
    names: new NameStore(null),
    version: 't',
    startedAt: clock,
    accounts: (s) => [{ id: 'acc', short: 'C', name: 'Conta C', color: '#f08a3c', configDir: '/x', sessions: s.get('acc') ?? 0, usageStatus: 'disabled' }],
    sources: () => [],
    accountName: () => 'Conta C',
    pinnedRooms,
    now: () => clock,
  });
  return { office, advance: (ms: number) => (clock += ms), now: () => clock };
}

describe('salas fixas', () => {
  it('valida o arquivo: caminho absoluto, pasta existente, sem repetir; conta pelo id ou pelo caminho', () => {
    const existe = new Set(['/p/a', '/p/b', '/p/c']);
    const { rooms, problems } = parsePinnedRooms(
      {
        rooms: [
          { path: '/p/a/', name: '  Projeto   A ', account: '.claude-empresa' },
          { path: 'relativo' },
          { path: '/p/sumiu' },
          { path: '/p/a' },
          { path: '/p/b', account: '/home/x/.claude-conta2/' },
          { path: '/p/c', name: '' },
        ],
      },
      (p) => existe.has(p),
    );
    expect(rooms).toEqual([
      { path: '/p/a', name: 'Projeto A', account: '.claude-empresa' },
      { path: '/p/b', account: '.claude-conta2' },
      { path: '/p/c' },
    ]);
    expect(problems).toHaveLength(2);
    expect(parsePinnedRooms({}, () => true).rooms).toEqual([]);
  });

  it('ficam nas primeiras vagas, vazias, e não são desmontadas quando o último sai', () => {
    const { office, advance, now } = makeOffice([
      { path: '/p/fixa', account: 'acc' },
      { path: '/p/outra' },
    ]);
    let snap = office.commit().snapshot;
    expect(snap.rooms.map((r) => [r.path, r.slot, r.pinned, r.account])).toEqual([
      ['/p/fixa', 0, true, 'acc'],
      ['/p/outra', 1, true, undefined],
    ]);
    expect(snap.agents).toHaveLength(0);

    office.addMain({ id: 'acc:1', account: 'acc', sessionId: 's1', cwd: '/p/fixa/', role: 'x', startedAt: now(), status: 'working' });
    office.addMain({ id: 'acc:2', account: 'acc', sessionId: 's2', cwd: '/p/loja', role: 'x', startedAt: now(), status: 'working' });
    snap = office.commit().snapshot;
    expect(snap.rooms.map((r) => r.path)).toEqual(['/p/fixa', '/p/outra', '/p/loja']);
    expect(snap.agents.find((a) => a.id === 'acc:1')?.roomId).toBe('/p/fixa');

    // os dois saem: a sala comum é desmontada, a fixa fica
    office.closeMain('acc:1');
    office.closeMain('acc:2');
    advance(Math.max(OFFLINE_GRACE_MS, DONE_GRACE_MS) + 1);
    office.tick();
    snap = office.commit().snapshot;
    expect(snap.agents).toHaveLength(0);
    expect(snap.rooms.map((r) => r.path)).toEqual(['/p/fixa', '/p/outra']);
  });
});
