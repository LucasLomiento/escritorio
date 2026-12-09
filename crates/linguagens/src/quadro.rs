//! O enquadramento do LSP: cada mensagem é um cabeçalho `Content-Length: N` (mais um `Content-Type` opcional),
//! uma linha em branco e N bytes de JSON. Pela saída do servidor as mensagens chegam partidas ou juntas: o leitor
//! junta os pedaços e devolve uma mensagem inteira de cada vez.

/// Uma mensagem maior que isto é lixo na saída (nenhum servidor manda 256 MB de uma vez).
const MAIOR_CORPO: usize = 256 * 1024 * 1024;
/// Um cabeçalho sem fim depois disto também.
const MAIOR_CABECALHO: usize = 16 * 1024;

pub fn enquadrar(corpo: &[u8]) -> Vec<u8> {
    let mut out = format!("Content-Length: {}\r\n\r\n", corpo.len()).into_bytes();
    out.extend_from_slice(corpo);
    out
}

#[derive(Debug, PartialEq, Eq)]
pub enum ErroQuadro {
    /// O cabeçalho veio sem `Content-Length` válido; os bytes dele foram descartados.
    Cabecalho(String),
}

#[derive(Default)]
pub struct Leitor {
    buf: Vec<u8>,
}

fn achar(buf: &[u8], agulha: &[u8]) -> Option<usize> {
    buf.windows(agulha.len()).position(|w| w == agulha)
}

impl Leitor {
    pub fn empurrar(&mut self, bytes: &[u8]) {
        self.buf.extend_from_slice(bytes);
    }

    /// A próxima mensagem inteira, se já chegou. Com cabeçalho ruim, descarta até o fim dele e avisa (o resto
    /// continua legível).
    pub fn proxima(&mut self) -> Result<Option<Vec<u8>>, ErroQuadro> {
        let Some(fim) = achar(&self.buf, b"\r\n\r\n") else {
            if self.buf.len() > MAIOR_CABECALHO {
                let n = self.buf.len();
                self.buf.clear();
                return Err(ErroQuadro::Cabecalho(format!("{n} bytes sem cabeçalho")));
            }
            return Ok(None);
        };
        let cab = String::from_utf8_lossy(&self.buf[..fim]).to_string();
        // procurado em qualquer lugar do cabeçalho: um servidor que escreve lixo na saída antes dele ainda é lido
        let minusculo = cab.to_ascii_lowercase();
        let tam = minusculo
            .rfind("content-length")
            .map(|i| &cab[i + "content-length".len()..])
            .and_then(|r| r.trim_start().strip_prefix(':'))
            .map(|r| r.trim_start().chars().take_while(char::is_ascii_digit).collect::<String>())
            .and_then(|n| n.parse::<usize>().ok())
            .filter(|n| *n <= MAIOR_CORPO);
        let ini = fim + 4;
        let Some(tam) = tam else {
            self.buf.drain(..ini);
            return Err(ErroQuadro::Cabecalho(cab));
        };
        if self.buf.len() < ini + tam {
            return Ok(None);
        }
        let corpo = self.buf[ini..ini + tam].to_vec();
        self.buf.drain(..ini + tam);
        Ok(Some(corpo))
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn todas(l: &mut Leitor) -> Vec<String> {
        let mut out = Vec::new();
        while let Ok(Some(m)) = l.proxima() {
            out.push(String::from_utf8(m).unwrap());
        }
        out
    }

    #[test]
    fn ida_e_volta() {
        let q = enquadrar(br#"{"a":1}"#);
        assert_eq!(q, b"Content-Length: 7\r\n\r\n{\"a\":1}".to_vec());
        let mut l = Leitor::default();
        l.empurrar(&q);
        assert_eq!(todas(&mut l), vec![r#"{"a":1}"#]);
        assert_eq!(l.proxima(), Ok(None));
    }

    #[test]
    fn mensagem_partida_byte_a_byte() {
        let q = enquadrar("{\"texto\":\"olá ✓\"}".as_bytes());
        let mut l = Leitor::default();
        let mut achadas = Vec::new();
        for b in &q {
            l.empurrar(&[*b]);
            achadas.extend(todas(&mut l));
        }
        assert_eq!(achadas, vec!["{\"texto\":\"olá ✓\"}"]);
    }

    #[test]
    fn varias_juntas_e_meia_no_fim() {
        let mut tudo = Vec::new();
        for i in 0..3 {
            tudo.extend(enquadrar(format!("{{\"id\":{i}}}").as_bytes()));
        }
        let meia = enquadrar(br#"{"id":99}"#);
        tudo.extend_from_slice(&meia[..meia.len() - 3]);
        let mut l = Leitor::default();
        l.empurrar(&tudo);
        assert_eq!(todas(&mut l), vec![r#"{"id":0}"#, r#"{"id":1}"#, r#"{"id":2}"#]);
        l.empurrar(&meia[meia.len() - 3..]);
        assert_eq!(todas(&mut l), vec![r#"{"id":99}"#]);
    }

    #[test]
    fn cabecalho_com_content_type_e_minusculas() {
        let mut l = Leitor::default();
        l.empurrar(b"content-length: 2\r\nContent-Type: application/vscode-jsonrpc; charset=utf-8\r\n\r\n{}");
        assert_eq!(todas(&mut l), vec!["{}"]);
    }

    #[test]
    fn lixo_antes_do_cabecalho() {
        let mut l = Leitor::default();
        l.empurrar(b"\nrunning 1 test\nqualquer coisa ... ");
        l.empurrar(&enquadrar(b"[1]"));
        assert_eq!(todas(&mut l), vec!["[1]"]);
    }

    #[test]
    fn cabecalho_ruim_e_descartado() {
        let mut l = Leitor::default();
        l.empurrar(b"X-Nada: 1\r\n\r\n");
        l.empurrar(&enquadrar(b"{}"));
        assert!(matches!(l.proxima(), Err(ErroQuadro::Cabecalho(_))));
        assert_eq!(todas(&mut l), vec!["{}"]);
    }
}
