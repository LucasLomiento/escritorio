//! Conferir que um PID ainda é aquele Claude Code antes de encerrá-lo ou assumi-lo (port de `pty/procinfo.ts`: no Linux
//! pelo `/proc`, no Windows pela API de processos). O registro de sessões (`<conta>/sessions/<pid>.json`) pode ficar para trás depois de um crash ou de
//! reiniciar o computador, e o PID pode ter sido reaproveitado por outro processo do usuário: aí "Encerrar" mandaria o
//! sinal para ele. Compara o início real do processo (do `/proc`) com o do registro e o nome do executável.

#[cfg(unix)]
use std::fs;

use nucleo::tipos::Ms;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProcInfo {
    /// Início do processo, em ms desde 1970.
    pub start_ms: Ms,
    /// Nome do executável (sem pasta).
    pub name: String,
}

/// O que o registro de sessões do Claude Code guarda sobre o processo.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RegisteredProc {
    pub started_at: Option<f64>,
    /// Windows (FILETIME exato): não acontece no Linux, mas um registro copiado pode trazer.
    pub proc_start: Option<String>,
}

/// O registro é gravado logo depois que o processo sobe: início real até 2 min antes (ou 5 s depois, relógio).
const START_BEFORE_MS: f64 = 120_000.0;
const START_AFTER_MS: f64 = 5_000.0;

/// Executável do Claude Code: `claude`, o Node/Bun que roda o pacote npm ou o binário nativo com nome de versão.
pub fn looks_like_claude(name: &str) -> bool {
    let n = name.trim();
    let n = n.rsplit(['/', '\\']).next().unwrap_or(n);
    let n = if n.len() >= 4 && n[n.len() - 4..].eq_ignore_ascii_case(".exe") { &n[..n.len() - 4] } else { n };
    if ["claude", "node", "bun"].iter().any(|x| n.eq_ignore_ascii_case(x)) {
        return true;
    }
    // /^\d+\.\d+\.\d+/
    let mut partes = n.splitn(3, '.');
    let digitos = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let (Some(a), Some(b), Some(c)) = (partes.next(), partes.next(), partes.next()) else { return false };
    digitos(a) && digitos(b) && c.bytes().next().is_some_and(|x| x.is_ascii_digit())
}

/// FILETIME (intervalos de 100 ns desde 1601) em ms desde 1970.
pub fn filetime_em_ms(ft: u64) -> Ms {
    (ft / 10_000) as Ms - 11_644_473_600_000
}

/// O processo vivo `info` é o mesmo que gravou `reg`?
pub fn same_process(reg: &RegisteredProc, info: &ProcInfo) -> bool {
    if !looks_like_claude(&info.name) {
        return false;
    }
    // Windows: o registro traz o início exato do processo (FILETIME)
    #[cfg(windows)]
    if let Some(ft) = reg.proc_start.as_deref().and_then(|s| s.trim().parse::<u64>().ok()) {
        return filetime_em_ms(ft) == info.start_ms;
    }
    let Some(inicio) = reg.started_at.filter(|n| n.is_finite()) else { return false };
    let s = info.start_ms as f64;
    s >= inicio - START_BEFORE_MS && s <= inicio + START_AFTER_MS
}

/// Início e nome de um processo vivo (None se ele não existe ou não deu para saber).
#[cfg(windows)]
pub fn read_proc_info(pid: u32) -> Option<ProcInfo> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::Foundation::{CloseHandle, FILETIME};
    use windows_sys::Win32::System::Threading::{GetProcessTimes, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
    if pid == 0 || !pid_alive(pid) {
        return None;
    }
    // SAFETY: abre o processo só para consultar; as estruturas são só saída; o handle fecha antes de sair.
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let zero = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
        let (mut criado, mut saiu, mut nucleo, mut usuario) = (zero, zero, zero, zero);
        let tempos = GetProcessTimes(h, &mut criado, &mut saiu, &mut nucleo, &mut usuario) != 0;
        let mut buf = vec![0u16; 32_768];
        let mut tam = buf.len() as u32;
        let nome = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut tam) != 0;
        CloseHandle(h);
        if !tempos || !nome {
            return None;
        }
        let ft = ((criado.dwHighDateTime as u64) << 32) | criado.dwLowDateTime as u64;
        let caminho = std::path::PathBuf::from(std::ffi::OsString::from_wide(&buf[..tam as usize]));
        let name = caminho.file_name()?.to_string_lossy().into_owned();
        Some(ProcInfo { start_ms: filetime_em_ms(ft), name })
    }
}

/// Início e nome de um processo vivo (None se ele não existe ou não deu para saber).
#[cfg(unix)]
pub fn read_proc_info(pid: u32) -> Option<ProcInfo> {
    if pid == 0 {
        return None;
    }
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // "pid (comm) estado ppid ...": o comm pode ter espaços e parênteses; o resto vem depois do último ')'
    let depois = &stat[stat.rfind(')')? + 1..];
    let campos: Vec<&str> = depois.split_whitespace().collect();
    // campo 22 (starttime) do stat; depois do ')' a contagem começa no campo 3
    let ticks: u64 = campos.get(22 - 3)?.parse().ok()?;
    let btime: u64 = fs::read_to_string("/proc/stat").ok()?.lines().find_map(|l| l.strip_prefix("btime ").and_then(|v| v.trim().parse().ok()))?;
    // SAFETY: consulta de configuração sem efeitos colaterais.
    let hz = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
    let hz = if hz > 0 { hz as u64 } else { 100 };
    // o nome do executável (o Node 26 renomeia a thread principal e o `comm` vira "node-MainThread"); sem acesso, o comm
    let name = fs::read_link(format!("/proc/{pid}/exe"))
        .ok()
        .and_then(|e| e.file_name().map(|n| n.to_string_lossy().trim_end_matches(" (deleted)").to_string()))
        .filter(|n| !n.is_empty())
        .or_else(|| fs::read_to_string(format!("/proc/{pid}/comm")).ok().map(|c| c.trim_end_matches('\n').to_string()))?;
    Some(ProcInfo { start_ms: (btime * 1000 + ticks * 1000 / hz) as Ms, name })
}

/// O processo existe (mesmo que seja de outro usuário) e não saiu?
#[cfg(windows)]
pub fn pid_alive(pid: u32) -> bool {
    nucleo::registro::pid_alive(pid as i64)
}

/// O processo existe (mesmo que seja de outro usuário)? Um zumbi (já saiu, esperando o pai colher) conta como encerrado.
#[cfg(unix)]
pub fn pid_alive(pid: u32) -> bool {
    let Some(p) = rustix::process::Pid::from_raw(pid as i32) else { return false };
    let existe = match rustix::process::test_kill_process(p) {
        Ok(()) => true,
        Err(e) => e == rustix::io::Errno::PERM,
    };
    existe && !zumbi(pid)
}

#[cfg(unix)]
fn zumbi(pid: u32) -> bool {
    let Ok(stat) = fs::read_to_string(format!("/proc/{pid}/stat")) else { return false };
    stat.rfind(')').and_then(|i| stat[i + 1..].split_whitespace().next()).is_some_and(|estado| estado == "Z" || estado == "X")
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn executavel_do_claude() {
        for n in ["claude", "/usr/bin/node", "bun", "2.1.332", "claude.exe", "CLAUDE"] {
            assert!(looks_like_claude(n), "{n}");
        }
        for n in ["bash", "vim", "1.2", "nodejs"] {
            assert!(!looks_like_claude(n), "{n}");
        }
    }

    #[test]
    fn mesmo_processo_pelo_inicio() {
        let p = ProcInfo { start_ms: 1_000_000, name: "claude".into() };
        assert!(same_process(&RegisteredProc { started_at: Some(1_000_500.0), proc_start: None }, &p));
        // PID reaproveitado: o processo vivo começou bem depois do registro
        assert!(!same_process(&RegisteredProc { started_at: Some(900_000.0), proc_start: None }, &p));
        assert!(!same_process(&RegisteredProc { started_at: None, proc_start: None }, &p));
        assert!(!same_process(&RegisteredProc { started_at: Some(1_000_500.0), proc_start: None }, &ProcInfo { start_ms: 1_000_000, name: "vim".into() }));
    }

    #[test]
    fn le_o_proprio_processo() {
        let eu = read_proc_info(std::process::id()).unwrap();
        let agora = crate::js::agora_ms();
        assert!(eu.start_ms <= agora + 2_000 && eu.start_ms > agora - 3_600_000, "{eu:?}");
        assert!(!eu.name.is_empty());
        assert!(pid_alive(std::process::id()));
        assert!(read_proc_info(0).is_none());
    }
}
