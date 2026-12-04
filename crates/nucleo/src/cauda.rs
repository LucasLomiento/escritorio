//! Leitura incremental de arquivos append-only (JSONL): devolve só as linhas completas novas,
//! guarda a linha parcial para o próximo ciclo (até [`MAX_LINE_BYTES`]) e detecta truncamento/rotação.
//! Port de `server/sources/tail.ts`.

use std::fs::{File, Metadata};
use std::io;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TailRead {
    pub lines: Vec<String>,
    /// O arquivo foi truncado ou substituído: a leitura recomeçou do início.
    pub reset: bool,
    /// O arquivo não existe (ainda ou mais).
    pub missing: bool,
    /// Ainda há bytes não lidos (o limite por leitura foi atingido).
    pub more: bool,
}

const NL: u8 = b'\n';
/// Quanto do começo do arquivo guardar para confirmar uma troca que só o birthtime aponta (ver `replaced`).
const HEAD_BYTES: u64 = 256;
/// Teto de uma linha JSONL. Em conversas reais do Claude Code e do Codex a maior linha ficou
/// em 5,8 MiB (tool_result grande, que precisa ser lido inteiro para virar atividade). 8 MiB
/// cobre isso com folga; acima, a linha é descartada até o `\n`.
pub const MAX_LINE_BYTES: usize = 8 * 1024 * 1024;
/// Limite padrão por leitura.
pub const MAX_CHUNK: usize = 8 * 1024 * 1024;

#[cfg(test)]
pub(crate) fn foi_avisado(chave: &str) -> bool {
    crate::log::foi_avisado(chave)
}

pub(crate) fn texto_linha_grande(path: &Path) -> String {
    let mb = MAX_LINE_BYTES / (1024 * 1024);
    format!("Linha com mais de {mb} MiB em {} foi ignorada até a próxima quebra.", path.display())
}

/// Avisa uma vez por arquivo que uma linha passou do teto e foi ignorada. Sem o conteúdo da linha.
pub fn warn_oversized_line(path: &Path) {
    crate::log::aviso_uma_vez(&format!("oversize-line:{}", path.display()), &texto_linha_grande(path));
}

// ------------------------------------------------------------------ linhas em pedaços

/// Linhas fechadas por um [`LineBuffer::push`].
#[derive(Debug, Default)]
pub struct Fed {
    pub lines: Vec<Vec<u8>>,
    /// Linhas descartadas por passarem do teto.
    pub discarded: usize,
}

/// Linha incompleta em pedaços: só entrega quando acha `\n`; acima de `max`, solta o acumulado e descarta até a
/// próxima quebra.
#[derive(Debug)]
pub struct LineBuffer {
    buf: Vec<u8>,
    skipping: bool,
    max: usize,
}

impl Default for LineBuffer {
    fn default() -> Self {
        Self::new()
    }
}

impl LineBuffer {
    pub fn new() -> Self {
        Self::with_max(MAX_LINE_BYTES)
    }

    pub fn with_max(max: usize) -> Self {
        Self { buf: Vec::new(), skipping: false, max }
    }

    pub fn reset(&mut self) {
        self.buf = Vec::new();
        self.skipping = false;
    }

    /// Consome `chunk` e devolve as linhas fechadas, sem o `\n`.
    pub fn push(&mut self, chunk: &[u8]) -> Fed {
        let mut fed = Fed::default();
        let mut i = 0;
        while i < chunk.len() {
            let nl = chunk[i..].iter().position(|&b| b == NL).map(|p| i + p);
            if self.skipping {
                let Some(nl) = nl else { return fed };
                self.skipping = false;
                i = nl + 1;
                continue;
            }
            let Some(nl) = nl else {
                let rest = chunk.len() - i;
                if rest > 0 && self.buf.len() + rest > self.max {
                    self.buf = Vec::new();
                    self.skipping = true;
                    fed.discarded += 1;
                } else if rest > 0 {
                    self.buf.extend_from_slice(&chunk[i..]);
                }
                return fed;
            };
            let total = self.buf.len() + (nl - i);
            if total > self.max {
                fed.discarded += 1;
                self.buf = Vec::new();
            } else if total > 0 {
                let mut line = std::mem::take(&mut self.buf);
                line.extend_from_slice(&chunk[i..nl]);
                fed.lines.push(line);
            }
            i = nl + 1;
        }
        fed
    }

    /// Resto sem `\n` no fim do arquivo; None se estiver vazio ou se a linha estourou o teto.
    pub fn flush(&mut self) -> Option<Vec<u8>> {
        if self.skipping || self.buf.is_empty() {
            return None;
        }
        Some(std::mem::take(&mut self.buf))
    }
}

// ------------------------------------------------------------------ stat

/// `mtimeMs` do Node: segundos * 1000 + nanossegundos / 1e6.
pub(crate) fn ms_de(t: io::Result<std::time::SystemTime>) -> f64 {
    match t.ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()) {
        Some(d) => d.as_secs() as f64 * 1000.0 + f64::from(d.subsec_nanos()) / 1e6,
        None => 0.0,
    }
}

/// O que o [`FileTail`] olha no stat.
#[derive(Clone, Copy, Debug)]
struct Stat {
    ino: Option<u64>,
    /// Momento de criação (0 quando o sistema de arquivos não informa).
    birthtime_ms: f64,
    mtime_ms: f64,
    size: u64,
}

#[cfg(test)]
pub(crate) mod simulacao {
    //! O stat que não ajuda (o `vi.mock('node:fs')` do `tail.fallback.test.ts`): Linux sem statx, em que o Node
    //! devolve o ctime como birthtime, e o inode reaproveitado de um arquivo apagado. Vale só para a thread do teste.
    use std::cell::Cell;
    thread_local! {
        pub(crate) static BIRTH_IS_CTIME: Cell<bool> = const { Cell::new(false) };
        pub(crate) static SAME_INO: Cell<bool> = const { Cell::new(false) };
    }
}

fn stat_de(m: &Metadata) -> Stat {
    #[cfg(unix)]
    let ino = {
        use std::os::unix::fs::MetadataExt;
        Some(m.ino())
    };
    #[cfg(not(unix))]
    let ino = None;
    #[allow(unused_mut)]
    let mut st = Stat { ino, birthtime_ms: ms_de(m.created()), mtime_ms: ms_de(m.modified()), size: m.len() };
    #[cfg(all(test, unix))]
    {
        use std::os::unix::fs::MetadataExt;
        if simulacao::BIRTH_IS_CTIME.with(|c| c.get()) {
            st.birthtime_ms = m.ctime() as f64 * 1000.0 + m.ctime_nsec() as f64 / 1e6;
        }
        if simulacao::SAME_INO.with(|c| c.get()) {
            st.ino = Some(1);
        }
    }
    st
}

/// Leitura posicional (não mexe no offset do arquivo), como o `readSync` com posição.
fn ler_em(f: &File, buf: &mut [u8], pos: u64) -> io::Result<usize> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::FileExt;
        f.read_at(buf, pos)
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::FileExt;
        f.seek_read(buf, pos)
    }
}

/// Os primeiros `max` bytes do arquivo, numa leitura posicional (não mexe no offset da leitura incremental).
fn read_head(f: &File, max: u64) -> io::Result<Vec<u8>> {
    let mut buf = vec![0u8; max as usize];
    if max > 0 {
        let n = ler_em(f, &mut buf, 0)?;
        buf.truncate(n);
    }
    Ok(buf)
}

pub struct FileTail {
    pub path: PathBuf,
    /// Próximo byte a ler.
    pub offset: u64,
    pub size: u64,
    pub mtime_ms: f64,
    /// Linha ainda sem `\n`. Acima de MAX_LINE_BYTES, o resto é descartado até a quebra.
    pending: LineBuffer,
    ino: Option<u64>,
    /// Momento de criação do arquivo (0 quando o sistema de arquivos não informa).
    birthtime_ms: f64,
    /// Começo do arquivo (até HEAD_BYTES); None = ainda não lido.
    head: Option<Vec<u8>>,
    max_chunk: usize,
}

impl FileTail {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self::with_max_chunk(path, MAX_CHUNK)
    }

    pub fn with_max_chunk(path: impl Into<PathBuf>, max_chunk: usize) -> Self {
        Self {
            path: path.into(),
            offset: 0,
            size: 0,
            mtime_ms: 0.0,
            pending: LineBuffer::new(),
            ino: None,
            birthtime_ms: 0.0,
            head: None,
            max_chunk,
        }
    }

    fn guarda(&mut self, st: &Stat) {
        self.ino = st.ino;
        self.birthtime_ms = st.birthtime_ms;
        self.size = st.size;
        self.mtime_ms = st.mtime_ms;
    }

    /// Posiciona a leitura nos últimos `max_bytes` do arquivo, alinhada no início da linha seguinte
    /// (a linha cortada é descartada). Devolve o offset escolhido (0 = arquivo inteiro).
    pub fn seek_tail(&mut self, max_bytes: u64) -> u64 {
        self.pending.reset();
        let Ok(f) = File::open(&self.path) else {
            self.offset = 0;
            return 0;
        };
        self.offset = self.seek_tail_em(&f, max_bytes).unwrap_or(self.offset);
        self.offset
    }

    fn seek_tail_em(&mut self, f: &File, max_bytes: u64) -> io::Result<u64> {
        let st = stat_de(&f.metadata()?);
        self.guarda(&st);
        self.head = Some(read_head(f, st.size.min(HEAD_BYTES))?);
        if st.size <= max_bytes {
            return Ok(0);
        }
        // Procura a primeira quebra de linha a partir de (início da janela - 1).
        let mut pos = st.size - max_bytes - 1;
        let mut buf = vec![0u8; 64 * 1024];
        while pos < st.size {
            let n = ler_em(f, &mut buf, pos)?;
            if n == 0 {
                break;
            }
            if let Some(i) = buf[..n].iter().position(|&b| b == NL) {
                return Ok(pos + i as u64 + 1);
            }
            pos += n as u64;
        }
        Ok(st.size)
    }

    /// Posiciona no fim do arquivo (só o que for escrito daqui em diante será lido).
    pub fn seek_end(&mut self) {
        self.pending.reset();
        self.head = None;
        match std::fs::metadata(&self.path) {
            Ok(m) => {
                let st = stat_de(&m);
                self.guarda(&st);
                self.offset = st.size;
            }
            Err(_) => self.offset = 0,
        }
    }

    /// O arquivo foi trocado por outro? O inode diferente basta, mas o sistema de arquivos pode reaproveitar o
    /// número de um arquivo apagado (ext4): por isso, quando os dois lados informam o momento de criação, ele também
    /// conta. Só que no Linux sem statx o Node devolve o ctime no lugar dele, e o ctime muda a cada escrita: a
    /// mudança do birthtime só vale se o começo do arquivo também mudou. O mesmo vale para o mtime: reescrever o
    /// arquivo no mesmo inode não muda o inode nem o birthtime, e com o mesmo tamanho (ou maior) o `size < offset`
    /// também não pega. Acrescentar linhas muda o mtime sem mexer no começo, então só uma mudança no começo conta.
    /// Sem inode (Windows), só o começo do arquivo decide (o Windows também devolve a data de criação antiga a um
    /// arquivo recriado com o mesmo nome logo depois de apagado, e o mtime pode não andar entre duas gravações
    /// seguidas): lá, o tamanho diferente também faz conferir o começo.
    fn replaced(&self, f: &File, st: &Stat) -> io::Result<bool> {
        match self.ino {
            Some(ino) if st.ino != Some(ino) => return Ok(true),
            Some(_) => {}
            None if cfg!(unix) => return Ok(false),
            None => {}
        }
        let born = self.birthtime_ms > 0.0 && st.birthtime_ms > 0.0 && st.birthtime_ms != self.birthtime_ms;
        let written = st.mtime_ms != self.mtime_ms || (self.ino.is_none() && st.size != self.size);
        if !born && !written {
            return Ok(false);
        }
        Ok(match &self.head {
            Some(head) => read_head(f, head.len() as u64)? != *head,
            None => false,
        })
    }

    pub fn read(&mut self) -> io::Result<TailRead> {
        let f = match File::open(&self.path) {
            Ok(f) => f,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(TailRead { missing: true, ..TailRead::default() }),
            Err(e) => return Err(e),
        };
        let st = stat_de(&f.metadata()?);
        let mut reset = false;
        if self.replaced(&f, &st)? || st.size < self.offset {
            self.offset = 0;
            self.pending.reset();
            self.head = None;
            reset = true;
        }
        self.guarda(&st);
        // O começo só é relido enquanto o arquivo ainda não chegou a HEAD_BYTES.
        let head_len = st.size.min(HEAD_BYTES);
        if self.head.as_ref().is_none_or(|h| (h.len() as u64) < head_len) {
            self.head = Some(read_head(&f, head_len)?);
        }
        let avail = st.size.saturating_sub(self.offset);
        if avail == 0 {
            return Ok(TailRead { reset, ..TailRead::default() });
        }
        let len = avail.min(self.max_chunk as u64) as usize;
        let mut chunk = vec![0u8; len];
        let n = ler_em(&f, &mut chunk, self.offset)?;
        self.offset += n as u64;
        let fed = self.pending.push(&chunk[..n]);
        if fed.discarded > 0 {
            warn_oversized_line(&self.path);
        }
        let mut lines = Vec::with_capacity(fed.lines.len());
        for buf in fed.lines {
            let mut line = String::from_utf8_lossy(&buf).into_owned();
            if line.ends_with('\r') {
                line.pop();
            }
            if !crate::js::trim(&line).is_empty() {
                lines.push(line);
            }
        }
        Ok(TailRead { lines, reset, missing: false, more: avail > len as u64 })
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::testes::PastaTemp;
    use std::fs::{self, OpenOptions};
    use std::io::Write;
    use std::time::Duration;

    fn append(path: &Path, dados: &[u8]) {
        OpenOptions::new().append(true).open(path).unwrap().write_all(dados).unwrap();
    }

    fn drain(t: &mut FileTail) -> Vec<String> {
        let mut all = Vec::new();
        for _ in 0..80 {
            let r = t.read().unwrap();
            all.extend(r.lines);
            if !r.more {
                return all;
            }
        }
        panic!("leitura não terminou");
    }

    /// Espera o relógio do sistema de arquivos andar (o ext4 grava os tempos em ticks de alguns ms).
    fn tick() {
        std::thread::sleep(Duration::from_millis(15));
    }

    fn arquivo() -> (PastaTemp, PathBuf) {
        let tmp = PastaTemp::nova();
        let file = tmp.dir.join("a.jsonl");
        (tmp, file)
    }

    #[test]
    fn le_so_linhas_completas_e_guarda_a_linha_parcial_para_o_proximo_ciclo() {
        let (_tmp, file) = arquivo();
        fs::write(&file, "{\"a\":1}\n{\"b\":").unwrap();
        let mut t = FileTail::new(&file);
        assert_eq!(t.read().unwrap().lines, ["{\"a\":1}"]);
        assert!(t.read().unwrap().lines.is_empty());
        append(&file, b"2}\n{\"c\":3}\n");
        assert_eq!(t.read().unwrap().lines, ["{\"b\":2}", "{\"c\":3}"]);
    }

    #[test]
    fn nao_quebra_caracteres_multibyte_divididos_entre_leituras() {
        let (_tmp, file) = arquivo();
        let line = serde_json::json!({ "t": "ação — café ☕" }).to_string();
        let buf = format!("{line}\n").into_bytes();
        fs::write(&file, &buf[..12]).unwrap();
        let mut t = FileTail::new(&file);
        assert!(t.read().unwrap().lines.is_empty());
        append(&file, &buf[12..]);
        assert_eq!(t.read().unwrap().lines, [line]);
    }

    #[test]
    fn detecta_truncamento_e_recomeca_do_inicio() {
        let (_tmp, file) = arquivo();
        fs::write(&file, "um\ndois\n").unwrap();
        let mut t = FileTail::new(&file);
        assert_eq!(t.read().unwrap().lines, ["um", "dois"]);
        fs::write(&file, "x\n").unwrap();
        let r = t.read().unwrap();
        assert!(r.reset);
        assert_eq!(r.lines, ["x"]);
    }

    #[test]
    fn detecta_arquivo_substituido_rotacao_mesmo_maior() {
        let (_tmp, file) = arquivo();
        fs::write(&file, "a\n").unwrap();
        let mut t = FileTail::new(&file);
        t.read().unwrap();
        fs::remove_file(&file).unwrap();
        fs::write(&file, "novo-1\nnovo-2\n").unwrap();
        let r = t.read().unwrap();
        assert!(r.reset);
        assert_eq!(r.lines, ["novo-1", "novo-2"]);
    }

    #[test]
    fn nao_trata_linhas_acrescentadas_ao_mesmo_arquivo_como_rotacao() {
        let (_tmp, file) = arquivo();
        fs::write(&file, "a\n").unwrap();
        let mut t = FileTail::new(&file);
        t.read().unwrap();
        append(&file, b"b\nc\n");
        let r = t.read().unwrap();
        assert!(!r.reset);
        assert_eq!(r.lines, ["b", "c"]);
    }

    // reescrita no mesmo inode
    #[test]
    fn mesmo_inode_conteudo_novo_do_mesmo_tamanho_recomeca_do_inicio() {
        let (_tmp, file) = arquivo();
        fs::write(&file, "aaaa\nbbbb\ncccc\n").unwrap();
        let mut t = FileTail::new(&file);
        assert_eq!(t.read().unwrap().lines, ["aaaa", "bbbb", "cccc"]);
        tick();
        fs::write(&file, "xxxx\nyyyy\nzzzz\n").unwrap(); // mesmo inode, mesmo tamanho
        let r = t.read().unwrap();
        assert!(r.reset);
        assert_eq!(r.lines, ["xxxx", "yyyy", "zzzz"]);
    }

    #[test]
    fn mesmo_inode_conteudo_novo_maior_recomeca_do_inicio() {
        let (_tmp, file) = arquivo();
        fs::write(&file, "um\ndois\n").unwrap();
        let mut t = FileTail::new(&file);
        t.read().unwrap();
        tick();
        fs::write(&file, "novo-1\nnovo-2\nnovo-3\n").unwrap();
        let r = t.read().unwrap();
        assert!(r.reset);
        assert_eq!(r.lines, ["novo-1", "novo-2", "novo-3"]);
    }

    #[test]
    fn mesmo_inode_so_acrescentar_linhas_nao_e_troca() {
        let (_tmp, file) = arquivo();
        fs::write(&file, "a\n").unwrap();
        let mut t = FileTail::new(&file);
        t.read().unwrap();
        tick();
        append(&file, b"b\n");
        let r = t.read().unwrap();
        assert_eq!((r.reset, r.lines), (false, vec!["b".to_string()]));
        tick();
        append(&file, b"c\n");
        let r = t.read().unwrap();
        assert_eq!((r.reset, r.lines), (false, vec!["c".to_string()]));
    }

    #[test]
    fn mesmo_inode_tocar_no_arquivo_sem_mudar_o_conteudo_nao_e_troca() {
        let (_tmp, file) = arquivo();
        fs::write(&file, "a\nb\n").unwrap();
        let mut t = FileTail::new(&file);
        t.read().unwrap();
        tick();
        let agora = std::time::SystemTime::now();
        let f = File::options().write(true).open(&file).unwrap();
        f.set_times(fs::FileTimes::new().set_accessed(agora).set_modified(agora)).unwrap();
        let r = t.read().unwrap();
        assert_eq!((r.reset, r.lines.len()), (false, 0));
    }

    #[test]
    fn informa_arquivo_inexistente_sem_lancar_erro() {
        let (tmp, _) = arquivo();
        let mut t = FileTail::new(tmp.dir.join("nao-existe.jsonl"));
        let r = t.read().unwrap();
        assert!(r.missing);
        assert!(r.lines.is_empty());
    }

    #[test]
    fn seek_tail_alinha_no_inicio_da_proxima_linha() {
        let (_tmp, file) = arquivo();
        let lines: Vec<String> = (0..50).map(|i| format!("linha-{i:03}")).collect();
        fs::write(&file, lines.iter().map(|l| format!("{l}\n")).collect::<String>()).unwrap();
        let mut t = FileTail::new(&file);
        let start = t.seek_tail(25);
        assert!(start > 0);
        let got = t.read().unwrap().lines;
        assert!(!got.is_empty());
        let padrao = crate::js::re(r"^linha-\d{3}$", "");
        assert!(got.iter().all(|l| padrao.is_match(l)));
        assert_eq!(got.last().unwrap(), "linha-049");
    }

    #[test]
    fn seek_tail_em_arquivo_pequeno_le_tudo() {
        let (_tmp, file) = arquivo();
        fs::write(&file, "a\nb\n").unwrap();
        let mut t = FileTail::new(&file);
        assert_eq!(t.seek_tail(1024), 0);
        assert_eq!(t.read().unwrap().lines, ["a", "b"]);
    }

    #[test]
    fn respeita_o_limite_por_leitura_e_sinaliza_que_ha_mais() {
        let (_tmp, file) = arquivo();
        fs::write(&file, "aaaa\nbbbb\ncccc\n").unwrap();
        let mut t = FileTail::with_max_chunk(&file, 6);
        let r1 = t.read().unwrap();
        assert_eq!(r1.lines, ["aaaa"]);
        assert!(r1.more);
        let mut all = r1.lines;
        for _ in 0..5 {
            all.extend(t.read().unwrap().lines);
        }
        assert_eq!(all, ["aaaa", "bbbb", "cccc"]);
    }

    #[test]
    fn descarta_a_linha_parcial_que_passa_do_teto_e_segue_na_proxima() {
        let (_tmp, file) = arquivo();
        fs::write(&file, vec![0x61u8; MAX_LINE_BYTES + 64 * 1024]).unwrap();
        let mut t = FileTail::with_max_chunk(&file, 256 * 1024);
        assert!(drain(&mut t).is_empty());
        append(&file, b"\n{\"ok\":1}\n");
        let lines = drain(&mut t);
        // O tamanho vem antes do texto: uma falha não despeja a linha gigante no diff.
        assert_eq!(lines.iter().map(String::len).collect::<Vec<_>>(), [8]);
        assert_eq!(lines, ["{\"ok\":1}"]);
        assert!(foi_avisado(&format!("oversize-line:{}", file.display())));
        assert!(texto_linha_grande(&file).contains("8 MiB"));
    }

    #[test]
    fn entrega_uma_linha_do_tamanho_exato_do_teto() {
        assert_eq!(MAX_LINE_BYTES, 8 * 1024 * 1024);
        let (_tmp, file) = arquivo();
        let mut dados = vec![0x62u8; MAX_LINE_BYTES];
        dados.extend_from_slice(b"\nok\n");
        fs::write(&file, dados).unwrap();
        let mut t = FileTail::with_max_chunk(&file, 256 * 1024);
        let lines = drain(&mut t);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].len(), MAX_LINE_BYTES);
        assert!(lines[0].bytes().all(|b| b == 0x62));
        assert_eq!(lines[1], "ok");
    }

    // FileTail com stat que não ajuda (tail.fallback.test.ts)
    fn ajusta(birth_is_ctime: bool, same_ino: bool) {
        simulacao::BIRTH_IS_CTIME.with(|c| c.set(birth_is_ctime));
        simulacao::SAME_INO.with(|c| c.set(same_ino));
    }
    /// Liga a simulação até o fim do escopo.
    struct Sim;
    impl Sim {
        fn liga(birth_is_ctime: bool, same_ino: bool) -> Sim {
            ajusta(birth_is_ctime, same_ino);
            Sim
        }
    }
    impl Drop for Sim {
        fn drop(&mut self) {
            ajusta(false, false);
        }
    }

    #[test]
    fn linux_sem_statx_linhas_acrescentadas_nao_contam_como_troca() {
        let _sim = Sim::liga(true, false);
        let (_tmp, file) = arquivo();
        fs::write(&file, "{\"a\":1}\n").unwrap();
        let mut t = FileTail::new(&file);
        t.seek_tail(1024);
        assert_eq!(t.read().unwrap().lines, ["{\"a\":1}"]);
        for n in [2, 3] {
            tick();
            append(&file, format!("{{\"a\":{n}}}\n").as_bytes());
            let r = t.read().unwrap();
            assert_eq!((r.reset, r.lines), (false, vec![format!("{{\"a\":{n}}}")]));
        }
    }

    #[test]
    fn inode_reaproveitado_a_troca_aparece_pelo_comeco_do_arquivo() {
        for birth_is_ctime in [false, true] {
            let _sim = Sim::liga(birth_is_ctime, true);
            let (_tmp, file) = arquivo();
            fs::write(&file, "velho-1\n").unwrap();
            let mut t = FileTail::new(&file);
            t.read().unwrap();
            tick();
            fs::remove_file(&file).unwrap();
            fs::write(&file, "novo-1\nnovo-2\n").unwrap();
            let r = t.read().unwrap();
            assert_eq!((r.reset, r.lines), (true, vec!["novo-1".to_string(), "novo-2".to_string()]));
        }
    }
}
