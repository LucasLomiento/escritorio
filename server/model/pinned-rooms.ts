// Salas fixas: pastas que ficam no prédio mesmo sem nenhuma sessão aberta, lidas de <dataDir>/pinned-rooms.json.
//
//   { "rooms": [ { "path": "/abs/projeto", "name": "Nome opcional", "account": ".claude-empresa" } ] }
//
// A ordem do arquivo é a ordem das vagas no prédio (as salas fixas pegam as primeiras). Vazia, a sala continua no
// prédio, e o "Nova sessão" dela abre na conta indicada (sem conta: a de quem estiver nela, ou a padrão). O nome vale como
// padrão: renomear pela interface continua tendo a palavra final.
import { readFileSync, statSync } from 'node:fs';
import { basename, isAbsolute } from 'node:path';
import { errMsg, log } from '../log';
import { tr } from '../../shared/i18n';
import { ROOM_NAME_MAX } from './room-aliases';
import { normalizeCwd } from './rooms';

export interface PinnedRoom {
  /** Pasta do projeto, normalizada como o id das salas (model/rooms.ts normalizeCwd). */
  path: string;
  name?: string;
  /** Id da conta do Claude Code (o nome da pasta da conta, ex.: ".claude-empresa"). */
  account?: string;
}

/** Valida o conteúdo do arquivo. `isDir` diz se a pasta existe (injetável nos testes). */
export function parsePinnedRooms(json: unknown, isDir: (p: string) => boolean): { rooms: PinnedRoom[]; problems: string[] } {
  const rooms: PinnedRoom[] = [];
  const problems: string[] = [];
  const list = (json as { rooms?: unknown } | null)?.rooms;
  if (!Array.isArray(list)) return { rooms, problems: [tr('falta a lista "rooms"')] };
  const seen = new Set<string>();
  for (const item of list) {
    const raw = (item as { path?: unknown } | null)?.path;
    if (typeof raw !== 'string' || !isAbsolute(raw.trim())) {
      problems.push(tr('sala sem caminho absoluto: {0}', [JSON.stringify(raw)]));
      continue;
    }
    const path = normalizeCwd(raw);
    if (seen.has(path)) continue;
    if (!isDir(path)) {
      problems.push(tr('pasta não encontrada: {0}', [path]));
      continue;
    }
    seen.add(path);
    const room: PinnedRoom = { path };
    const name = (item as { name?: unknown }).name;
    if (typeof name === 'string' && name.trim()) room.name = name.replace(/\s+/g, ' ').trim().slice(0, ROOM_NAME_MAX);
    const account = (item as { account?: unknown }).account;
    // aceita o id da conta ou o caminho da pasta dela
    if (typeof account === 'string' && account.trim()) room.account = account.includes('/') ? basename(normalizeCwd(account)) : account.trim();
    rooms.push(room);
  }
  return { rooms, problems };
}

export function loadPinnedRooms(file: string): PinnedRoom[] {
  let json: unknown;
  try {
    json = JSON.parse(readFileSync(file, 'utf8'));
  } catch (err) {
    if ((err as NodeJS.ErrnoException).code !== 'ENOENT') log.warn(tr('{0} ilegível ({1}); sem salas fixas.', [file, errMsg(err)]));
    return [];
  }
  const isDir = (p: string) => {
    try {
      return statSync(p).isDirectory();
    } catch {
      return false;
    }
  };
  const { rooms, problems } = parsePinnedRooms(json, isDir);
  for (const p of problems) log.warn(tr('Salas fixas: {0}', [p]));
  return rooms;
}
