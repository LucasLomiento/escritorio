// Liga a trava de rede (net-lock.ts) assim que é importado. É o primeiro import de server/index.ts.
import { installNetLock } from './net-lock';

installNetLock();
