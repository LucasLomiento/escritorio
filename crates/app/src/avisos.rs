//! Avisos (port de `client/src/ui/toasts.ts`, `notify.ts` e dos sons de `client/src/audio`): os avisos rápidos no canto
//! de baixo, à direita (iguais em 20 s viram um só, com contador; "precisa de você" fica até ele deixar de esperar), o
//! sino de "precisa de você" e o estalo de tarefa concluída (sintetizados aqui, tocados pelo `pw-play`), e a notificação
//! do sistema do Linux (`notify-send`; o que sai notificado e o toast do Windows ficam em `notificacoes`).

use nucleo::tipos::{AgentInfo, AgentStatus, Notice, NoticeLevel};
use std::time::{Duration, Instant};

const MAX_VISIVEIS: usize = 4;
/** Avisos iguais dentro desta janela viram um só (com contador). */
const DEDUPE_MS: i64 = 20_000;

fn vida(n: NoticeLevel) -> Option<Duration> {
    match n {
        NoticeLevel::Info => Some(Duration::from_millis(5_000)),
        NoticeLevel::Success => Some(Duration::from_millis(6_000)),
        NoticeLevel::Warn => Some(Duration::from_millis(9_000)),
        NoticeLevel::Alert => None,
    }
}

#[derive(Clone, Debug)]
pub struct Toast {
    pub chave: String,
    pub aviso: Notice,
    pub repeticoes: u32,
    /// Quando some (None: só fechando, ou o "precisa de você").
    pub ate: Option<Instant>,
    /// Com o mouse em cima, o tempo para; guarda quanto faltava.
    pub pausado: Option<Duration>,
}

#[derive(Default)]
pub struct Toasts {
    pub lista: Vec<Toast>,
}

impl Toasts {
    pub fn empurrar(&mut self, n: Notice, agora: Instant) {
        let chave = format!("{:?}|{}|{}", n.level, n.agent_id.as_deref().unwrap_or(""), n.text);
        if let Some(t) = self.lista.iter_mut().find(|t| t.chave == chave && n.at - t.aviso.at < DEDUPE_MS) {
            t.repeticoes += 1;
            t.ate = vida(n.level).map(|v| agora + v);
            t.aviso = n;
            return;
        }
        // um novo "precisa de você" do mesmo agente substitui o anterior
        if n.level == NoticeLevel::Alert && n.agent_id.is_some() {
            self.lista.retain(|t| !(t.aviso.level == NoticeLevel::Alert && t.aviso.agent_id == n.agent_id));
        }
        self.lista.push(Toast { chave, ate: vida(n.level).map(|v| agora + v), aviso: n, repeticoes: 1, pausado: None });
        while self.lista.len() > MAX_VISIVEIS {
            let i = self.lista.iter().position(|t| t.aviso.level != NoticeLevel::Alert).unwrap_or(0);
            self.lista.remove(i);
        }
    }

    /// Tira os vencidos e os "precisa de você" de quem já não espera (ou saiu). Devolve se mudou.
    pub fn limpar(&mut self, agentes: &[AgentInfo], agora: Instant) -> bool {
        let antes = self.lista.len();
        self.lista.retain(|t| {
            if t.pausado.is_none() && t.ate.is_some_and(|a| agora >= a) {
                return false;
            }
            if t.aviso.level == NoticeLevel::Alert
                && let Some(id) = &t.aviso.agent_id {
                    return agentes.iter().any(|a| &a.id == id && a.status == AgentStatus::Waiting);
                }
            true
        });
        self.lista.len() != antes
    }

    pub fn fechar(&mut self, chave: &str) {
        self.lista.retain(|t| t.chave != chave);
    }

    /// Mouse em cima: o tempo para; ao sair, volta (no mínimo 1,5 s).
    pub fn pausar(&mut self, chave: &str, sim: bool, agora: Instant) {
        let Some(t) = self.lista.iter_mut().find(|t| t.chave == chave) else { return };
        if sim {
            if let Some(a) = t.ate.take() {
                t.pausado = Some(a.saturating_duration_since(agora).max(Duration::from_millis(1_500)));
            }
        } else if let Some(r) = t.pausado.take() {
            t.ate = Some(agora + r);
        }
    }
}

// ---------------------------------------------------------------- sons

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Som {
    /// Sino suave: "precisa de você".
    Sino,
    /// Estalo: tarefa concluída.
    Estalo,
}

/// Decide se o som toca agora (o agendador do app original): sino e estalo dividem o canal (1,2 s entre eles). Os dois
/// tocam com a janela em segundo plano: no app original o estalo só calava com a janela minimizada, e aqui ficar sem foco
/// (você trabalhando no outro monitor) calava a resposta do chat. Devolve o ganho (curva do volume: v²).
#[derive(Default)]
pub struct Agendador {
    ultimo: Option<Instant>,
}

impl Agendador {
    pub fn decidir(&mut self, ligado: bool, volume: u8, agora: Instant) -> Option<f32> {
        if !ligado || volume == 0 {
            return None;
        }
        if self.ultimo.is_some_and(|u| agora.duration_since(u) < Duration::from_millis(1_200)) {
            return None;
        }
        let v = volume.min(100) as f32 / 100.;
        let g = v * v;
        if g <= 0.0005 {
            return None;
        }
        self.ultimo = Some(agora);
        Some(g)
    }
}

const TAXA: u32 = 44_100;

/// Uma nota com ataque curto e queda exponencial (o `tone` do sintetizador do app original).
#[allow(clippy::too_many_arguments)]
fn nota(buf: &mut [f32], forma: fn(f32) -> f32, freq: f32, ate_freq: Option<f32>, inicio: f32, pico: f32, ataque: f32, queda: f32) {
    let i0 = (inicio * TAXA as f32) as usize;
    let n = ((ataque + queda + 0.05) * TAXA as f32) as usize;
    let mut fase = 0f32;
    for k in 0..n {
        let i = i0 + k;
        if i >= buf.len() {
            break;
        }
        let t = k as f32 / TAXA as f32;
        // varredura exponencial da frequência nos primeiros min(queda, 80 ms)
        let f = match ate_freq {
            Some(f2) => {
                let d = queda.min(0.08);
                if t < d { freq * (f2 / freq).powf(t / d) } else { f2 }
            }
            None => freq,
        };
        fase += f / TAXA as f32;
        let env = if t < ataque {
            0.0001 * (pico.max(0.0002) / 0.0001).powf(t / ataque)
        } else if t < ataque + queda {
            pico.max(0.0002) * (0.0001 / pico.max(0.0002)).powf((t - ataque) / queda)
        } else {
            0.
        };
        buf[i] += forma(fase.fract()) * env;
    }
}

fn seno(x: f32) -> f32 {
    (x * std::f32::consts::TAU).sin()
}

fn triangulo(x: f32) -> f32 {
    1. - 4. * (x - 0.5).abs()
}

/// O som em WAV (PCM 16 bits, mono), já com o ganho.
pub fn wav(som: Som, ganho: f32) -> Vec<u8> {
    let dur = match som {
        Som::Sino => 1.4,
        Som::Estalo => 0.25,
    };
    let mut buf = vec![0f32; (dur * TAXA as f32) as usize];
    match som {
        Som::Sino => {
            nota(&mut buf, seno, 880., None, 0., 0.16 * ganho, 0.012, 1.1);
            nota(&mut buf, seno, 1318.5, None, 0., 0.08 * ganho, 0.012, 1.1);
            nota(&mut buf, seno, 1174.7, None, 0.14, 0.1 * ganho, 0.012, 1.1);
        }
        Som::Estalo => nota(&mut buf, triangulo, 740., Some(330.), 0., 0.14 * ganho, 0.008, 0.15),
    }
    let dados: Vec<u8> = buf.iter().flat_map(|s| ((s.clamp(-1., 1.) * 32767.) as i16).to_le_bytes()).collect();
    let mut w = Vec::with_capacity(44 + dados.len());
    w.extend_from_slice(b"RIFF");
    w.extend_from_slice(&(36 + dados.len() as u32).to_le_bytes());
    w.extend_from_slice(b"WAVEfmt ");
    w.extend_from_slice(&16u32.to_le_bytes());
    w.extend_from_slice(&1u16.to_le_bytes());
    w.extend_from_slice(&1u16.to_le_bytes());
    w.extend_from_slice(&TAXA.to_le_bytes());
    w.extend_from_slice(&(TAXA * 2).to_le_bytes());
    w.extend_from_slice(&2u16.to_le_bytes());
    w.extend_from_slice(&16u16.to_le_bytes());
    w.extend_from_slice(b"data");
    w.extend_from_slice(&(dados.len() as u32).to_le_bytes());
    w.extend_from_slice(&dados);
    w
}

/// Toca o som (numa thread, direto da memória, pelo `PlaySoundW` do Windows).
#[cfg(windows)]
pub fn tocar(som: Som, ganho: f32) {
    // os testes nunca tocam som (a janela de teste recebe avisos como a de verdade)
    if cfg!(test) {
        return;
    }
    std::thread::spawn(move || {
        use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_MEMORY, SND_NODEFAULT, SND_SYNC};
        let dados = wav(som, ganho);
        // SAFETY: `dados` é um WAV inteiro na memória e vive até o fim da chamada (síncrona).
        unsafe { PlaySoundW(dados.as_ptr() as *const u16, std::ptr::null_mut(), SND_MEMORY | SND_SYNC | SND_NODEFAULT) };
    });
}

/// Toca o som (numa thread: grava o WAV na pasta do app em `$XDG_RUNTIME_DIR` e chama o `pw-play`, ou o `paplay`).
#[cfg(not(windows))]
pub fn tocar(som: Som, ganho: f32) {
    // os testes nunca tocam som (a janela de teste recebe avisos como a de verdade)
    if cfg!(test) {
        return;
    }
    std::thread::spawn(move || {
        let pasta = std::env::var_os("XDG_RUNTIME_DIR").map(std::path::PathBuf::from).unwrap_or_else(std::env::temp_dir).join("escritorio-rs");
        let _ = std::fs::create_dir_all(&pasta);
        let arq = pasta.join(match som {
            Som::Sino => "sino.wav",
            Som::Estalo => "estalo.wav",
        });
        if std::fs::write(&arq, wav(som, ganho)).is_err() {
            return;
        }
        let ok = std::process::Command::new("pw-play").arg(&arq).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status().is_ok_and(|s| s.success());
        if !ok {
            let _ = std::process::Command::new("paplay").arg(&arq).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status();
        }
    });
}

/// Notificação do sistema pelo `notify-send` (o título é o nome do agente); `true` se a pessoa clicou nela (bloqueia
/// até ela sumir: chamar fora da thread da interface). No Windows, o toast vai pela GPUI (`notificacoes::mostrar`).
#[cfg(not(windows))]
pub fn notificar(titulo: &str, corpo: &str, icone: Option<&str>) -> bool {
    let mut c = std::process::Command::new("notify-send");
    c.args(["-a", "Office", "-A", &format!("default={}", tr!("Abrir"))]);
    if let Some(i) = icone {
        c.args(["-i", i]);
    }
    c.arg(titulo).arg(corpo);
    c.output().is_ok_and(|o| String::from_utf8_lossy(&o.stdout).trim() == "default")
}

#[cfg(test)]
mod testes {
    use super::*;

    fn aviso(level: NoticeLevel, agente: Option<&str>, texto: &str, at: i64) -> Notice {
        Notice { id: format!("{at}"), level, text: texto.into(), agent_id: agente.map(String::from), room_id: None, at }
    }

    #[test]
    fn iguais_em_vinte_segundos_viram_um_com_contador() {
        let mut t = Toasts::default();
        let agora = Instant::now();
        t.empurrar(aviso(NoticeLevel::Info, None, "oi", 0), agora);
        t.empurrar(aviso(NoticeLevel::Info, None, "oi", 10_000), agora);
        assert_eq!(t.lista.len(), 1);
        assert_eq!(t.lista[0].repeticoes, 2);
        t.empurrar(aviso(NoticeLevel::Info, None, "oi", 40_000), agora);
        assert_eq!(t.lista.len(), 2);
    }

    #[test]
    fn no_maximo_quatro_e_o_alerta_fica() {
        let mut t = Toasts::default();
        let agora = Instant::now();
        t.empurrar(aviso(NoticeLevel::Alert, Some("a"), "precisa", 0), agora);
        for i in 0..5 {
            t.empurrar(aviso(NoticeLevel::Info, None, &format!("x{i}"), i), agora);
        }
        assert_eq!(t.lista.len(), 4);
        assert!(t.lista.iter().any(|x| x.aviso.level == NoticeLevel::Alert));
    }

    #[test]
    fn toca_ligado_e_espera_o_intervalo_entre_dois_sons() {
        let mut a = Agendador::default();
        let t0 = Instant::now();
        assert!(a.decidir(true, 60, t0).is_some());
        // o sino e o estalo dividem o canal: 1,2 s entre um e outro
        assert!(a.decidir(true, 60, t0 + Duration::from_millis(500)).is_none());
        assert!(a.decidir(true, 60, t0 + Duration::from_millis(1_300)).is_some());
        assert!(a.decidir(false, 60, t0 + Duration::from_secs(5)).is_none());
        assert!(a.decidir(true, 0, t0 + Duration::from_secs(10)).is_none());
    }

    #[test]
    fn wav_tem_cabecalho_e_amostras() {
        let w = wav(Som::Estalo, 0.36);
        assert_eq!(&w[0..4], b"RIFF");
        assert_eq!(w.len(), 44 + (0.25 * TAXA as f32) as usize * 2);
        assert!(w[44..].iter().any(|b| *b != 0));
    }
}
