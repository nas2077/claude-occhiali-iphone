//! Il leggio con un telefono che fa i capricci: pezzi lenti, persi, doppi, in disordine, collegamento che cade e torna,
//! e una persona che intanto ferma, riparte e gira la rotella. Tutto a caso, ma con semi fissi.

use std::string::String;
use std::vec::Vec;

use io_local_protocol::reader::Lettura;
use io_local_ui::standby;

use super::*;

struct Caso(u64);

impl Caso {
    fn n(&mut self, sotto: u32) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 20) % u64::from(sotto)) as u32
    }
}

struct Mondo {
    app: ReaderApp,
    anim: DefaultAnimBank,
    cmds: ShellCmdQueue,
    testo: String,
    caso: Caso,
    /// Quando arriva, e da dove comincia.
    in_viaggio: Vec<(f32, u32)>,
    ora: f32,
    /// Fino a quando non c'è collegamento.
    giu: f32,
    capricci: bool,
    /// Ogni parola accesa: dove comincia e dove finisce nel testo intero.
    dette: Vec<(usize, usize)>,
    chieste: usize,
}

impl Mondo {
    fn nuovo(testo: String, parole_min: u16, carattere: u8, seme: u64, capricci: bool) -> Self {
        let mut m = Self {
            app: ReaderApp::new_standby(),
            anim: DefaultAnimBank::new(),
            cmds: ShellCmdQueue::new(),
            testo,
            caso: Caso(seme * 0x9E37_79B9 + 77),
            in_viaggio: Vec::new(),
            ora: 0.0,
            giu: 0.0,
            capricci,
            dette: Vec::new(),
            chieste: 0,
        };
        let meta = BookMeta {
            book_id: 41,
            total_bytes: m.testo.len() as u32,
            cur_offset: 0,
            title: hs("Libro"),
            chapter: HString::new(),
            lettura: Some(Lettura { parole_min, carattere }),
        };
        m.app.on_protocol(&AppPayload::Reader(ReaderMessage::Meta(meta)), &SystemSnapshot::default(), &mut m.cmds);
        m
    }

    fn consegna(&mut self, offset: u32) {
        let da = offset as usize;
        if da >= self.testo.len() {
            return;
        }
        let mut a = (da + 340).min(self.testo.len());
        while a < self.testo.len() && !self.testo.is_char_boundary(a) {
            a -= 1;
        }
        let mut filo = std::vec![1u8, 3, 2];
        filo.extend(41u32.to_le_bytes());
        filo.extend(offset.to_le_bytes());
        filo.extend(((a - da) as u16).to_le_bytes());
        filo.extend(&self.testo.as_bytes()[da..a]);
        let arrivato = ReaderMessage::decode(&filo).unwrap();
        self.app.on_protocol(&AppPayload::Reader(arrivato), &SystemSnapshot::default(), &mut self.cmds);
    }

    fn passo(&mut self, dt: f32) {
        self.ora += dt;
        for cmd in core::mem::take(&mut self.cmds) {
            let ShellCmd::RequestReaderChunk { offset, .. } = cmd else { continue };
            self.chieste += 1;
            if !self.capricci {
                self.in_viaggio.push((self.ora + 0.1, offset));
                continue;
            }
            if self.ora < self.giu || self.caso.n(100) < 12 {
                continue;
            }
            for _ in 0..1 + u32::from(self.caso.n(100) < 12) {
                let ritardo = if self.caso.n(100) < 10 { 1.0 + self.caso.n(3_000) as f32 / 1_000.0 } else { 0.03 + self.caso.n(600) as f32 / 1_000.0 };
                self.in_viaggio.push((self.ora + ritardo, offset));
            }
        }
        while let Some(i) = self.in_viaggio.iter().position(|p| p.0 <= self.ora) {
            let (_, offset) = self.in_viaggio.swap_remove(i);
            if self.ora >= self.giu {
                self.consegna(offset);
            }
        }
        self.app.tick(dt, &SystemSnapshot::default(), &mut self.anim, &mut self.cmds);
        let (da, a) = (self.app.buf_start_offset() as usize, self.app.buf_end_offset() as usize);
        assert!(self.app.text() == &self.testo[da..a], "quello che si tiene è un pezzo esatto del testo: {da}..{a}");
        if let Some(parola) = self.app.parola() {
            let inizio = da + (parola.as_ptr() as usize - self.app.text().as_ptr() as usize);
            let fine = inizio + parola.len();
            match self.dette.last_mut() {
                Some(ultima) if ultima.0 == inizio => ultima.1 = fine,
                _ => self.dette.push((inizio, fine)),
            }
        }
    }

    /// Disegna; torna le righe del testo: dove cominciano (nel testo intero), la mezzeria e se ci sta la parola accesa.
    fn disegna(&mut self) -> Vec<(usize, f32, bool)> {
        let mut b = MockBackend::new();
        self.app.render(&mut StereoPainter::new(&mut b), &SystemSnapshot::default(), &mut self.anim, &mut HitTable::new());
        let l = self.app.leggio.unwrap();
        let accesa = self.app.riga_di(l.parola);
        let da = self.app.buf_start_offset() as usize;
        (0..self.app.line_count())
            .map(|n| (da + self.app.lines[n].start as usize, n as f32 * self.app.line_height() - self.app.scroll_y(), n == accesa))
            .collect()
    }

    fn tocca(&mut self, input: AppInput) {
        self.app.on_input(input, &SystemSnapshot::default(), &mut self.anim, &mut self.cmds);
    }

    /// Dalla prima all'ultima, ogni parola una volta sola e in ordine: fra una e l'altra solo spazi.
    fn controlla_tutte(&self, nome: &str) {
        let mut fin_qui = 0;
        for &(da, a) in &self.dette {
            assert!(da >= fin_qui, "{nome}: {da} detta due volte (si era a {fin_qui})");
            assert!(self.testo[fin_qui..da].trim().is_empty(), "{nome}: saltato {:?}", &self.testo[fin_qui..da]);
            fin_qui = a;
        }
        assert!(self.testo[fin_qui..].trim().is_empty(), "{nome}: manca la fine da {fin_qui} su {}", self.testo.len());
    }
}

/// Testi difficili, ognuno a modo suo.
fn testi() -> Vec<(&'static str, String)> {
    let mut c = Caso(99);
    let mut misto = String::new();
    for n in 0..1_400 {
        match c.n(40) {
            0 => misto.push_str(&"lunghissima".repeat(4 + c.n(14) as usize)),
            1 => misto.push_str("\n\n\n\n"),
            2 => misto.push_str("è"),
            3 => misto.push_str("«Perché?»"),
            _ => misto.push_str(&std::format!("più{n}")),
        }
        misto.push(if c.n(12) == 0 { '\n' } else { ' ' });
    }
    std::vec![
        ("libro", libro(1_300)),
        ("righe corte", (0..2_600).map(|n| std::format!("{}\n", n % 10)).collect()),
        ("righe vuote", (0..900).map(|n| std::format!("sì{n}\n{}", "\n".repeat(n % 7))).collect()),
        ("parole enormi", (0..14).map(|n| std::format!("{} ", std::format!("così{n}è").repeat(20 + n * 9))).collect()),
        ("una parola sola", "à".repeat(4_700)),
        ("misto", misto),
        ("solo spazi", " \n \r\n\t".repeat(120)),
        ("altro alfabeto", "第一章绯红痛好痛头好痛光怪陆离满是低语的梦境迅速破碎，".repeat(60)),
        ("una lettera", "a".into()),
    ]
}

#[test]
fn ogni_parola_si_accende_una_volta_e_si_arriva_in_fondo_anche_con_un_telefono_che_fa_i_capricci() {
    for (i, (nome, testo)) in testi().into_iter().enumerate() {
        for giro in 0..4u64 {
            let (parole, carattere) = [(40 * 9, 16), (400, 26), (400, 22), (250, 18)][giro as usize];
            let mut m = Mondo::nuovo(testo.clone(), parole, carattere, i as u64 * 10 + giro, giro != 0);
            let mut passi = 0;
            while !m.app.leggio.unwrap().finito {
                passi += 1;
                assert!(passi < 120_000, "{nome}/{giro}: fermo a {} su {}", m.app.current_byte_offset(), m.testo.len());
                if giro != 0 && m.caso.n(6_000) == 0 {
                    // Il collegamento cade: da un secondo a venticinque.
                    m.giu = m.ora + 1.0 + m.caso.n(24) as f32;
                    m.in_viaggio.clear();
                }
                m.passo(1.0 / 30.0);
                if m.caso.n(3) > 0 {
                    let _ = m.disegna();
                }
            }
            m.controlla_tutte(&std::format!("{nome}/{giro}"));
            assert_eq!(m.app.current_byte_offset() as usize, m.testo.len(), "{nome}");
            assert!(m.chieste < 60 + m.testo.len() / 20, "{nome}/{giro}: {} domande al telefono", m.chieste);
        }
    }
}

#[test]
fn le_righe_salgono_soltanto_e_quella_accesa_resta_in_mezzo_anche_quando_arriva_un_pezzo() {
    for (nome, testo) in testi().into_iter().filter(|t| t.0 != "solo spazi") {
        for carattere in [16, 26] {
            let mut m = Mondo::nuovo(testo.clone(), 400, carattere, 5, false);
            let mut prima: Vec<(usize, f32, bool)> = Vec::new();
            for _ in 0..6_000 {
                if m.app.leggio.unwrap().finito {
                    break;
                }
                m.passo(1.0 / 60.0);
                let ora = m.disegna();
                let lh = m.app.line_height();
                // Più righe vuote di fila si passano in un colpo.
                let vuote = if nome.contains("vuote") || nome == "misto" { 7.0 } else { 0.0 };
                for &(da, y, accesa) in &ora {
                    if accesa {
                        assert!(y > -0.6 * lh && y < (1.6 + vuote) * lh, "{nome}/{carattere}: la riga accesa ({da}) è a {y}");
                    }
                    // Solo quelle che si vedono.
                    if y.abs() > standby::MID_Y {
                        continue;
                    }
                    if let Some(&(_, y0, _)) = prima.iter().find(|p| p.0 == da) {
                        assert!(y <= y0 + 0.2 && y > y0 - (0.5 + 0.1 * vuote) * lh, "{nome}/{carattere}: la riga {da} salta da {y0} a {y}");
                    }
                }
                prima = ora;
            }
        }
    }
}

#[test]
fn fermarsi_ripartire_e_girare_la_rotella_a_caso_non_perde_mai_il_segno() {
    for seme in 0..40u64 {
        let (nome, testo) = testi().swap_remove((seme % 9) as usize);
        let mut m = Mondo::nuovo(testo, 400, [16, 18, 22, 26][(seme % 4) as usize], seme, true);
        for _ in 0..4_000 {
            let prima = m.app.current_byte_offset();
            let mut indietro = false;
            match m.caso.n(400) {
                0..=3 => m.tocca(AppInput::CrownPress),
                4 => m.tocca(AppInput::TempleTap),
                5..=14 => {
                    let quante = m.caso.n(41) as i16 - 25;
                    indietro = quante < 0;
                    m.tocca(AppInput::CrownRotate(quante));
                    if indietro {
                        assert!(m.app.current_byte_offset() <= prima, "{nome}/{seme}: indietro di {quante} va avanti");
                    }
                }
                15 => (m.giu = m.ora + m.caso.n(20) as f32, m.in_viaggio.clear()).1,
                _ => {}
            }
            let prima = m.app.current_byte_offset();
            m.passo(1.0 / 30.0);
            let dopo = m.app.current_byte_offset();
            // Da sola la lettura va avanti di poco; un pezzo che arriva non la sposta.
            assert!(dopo < prima + 1_700, "{nome}/{seme}: da {prima} a {dopo}");
            assert!(indietro || dopo >= prima || prima - dopo < 1_700, "{nome}/{seme}: da {prima} a {dopo}");
            let righe = m.disegna();
            assert!(righe.is_empty() || righe.iter().filter(|r| r.2).count() == 1);
        }
        // Lasciato in pace, col telefono che torna, arriva sempre in fondo.
        (m.capricci, m.giu) = (false, 0.0);
        if m.app.is_paused() {
            m.tocca(AppInput::CrownPress);
        }
        m.dette.clear();
        for _ in 0..60_000 {
            m.passo(1.0 / 30.0);
            if m.app.leggio.unwrap().finito {
                break;
            }
        }
        assert!(m.app.leggio.unwrap().finito, "{nome}/{seme}: fermo a {} su {}", m.app.current_byte_offset(), m.testo.len());
        assert!(m.dette.windows(2).all(|d| d[1].0 >= d[0].1 && m.testo[d[0].1..d[1].0].trim().is_empty()), "{nome}/{seme}");
    }
}

#[test]
fn un_libro_intero_si_legge_dalla_prima_all_ultima_parola() {
    // Mezzo milione di lettere: quasi quattro ore al passo più svelto.
    let mut m = Mondo::nuovo(libro(42_000), 400, 16, 3, true);
    let mut passi = 0u32;
    while !m.app.leggio.unwrap().finito {
        passi += 1;
        assert!(passi < 400_000, "fermo a {}", m.app.current_byte_offset());
        m.passo(0.1);
        if passi % 7 == 0 {
            let _ = m.disegna();
        }
    }
    m.controlla_tutte("libro intero");
}

#[test]
fn un_testo_vuoto_e_finito_subito_e_non_si_aspetta_il_telefono() {
    let mut m = Mondo::nuovo(String::new(), 120, 16, 1, false);
    m.passo(0.1);
    assert!(m.app.leggio.unwrap().finito && !m.app.stays_awake() && m.chieste == 0);
    for _ in 0..400 {
        m.passo(0.1);
    }
    assert!(!m.app.senza_telefono());
    let mut b = MockBackend::new();
    m.app.render(&mut StereoPainter::new(&mut b), &SystemSnapshot::default(), &mut m.anim, &mut HitTable::new());
    assert!(b.big_cmds().any(|c| c.0 == "Fine"), "{:?}", b.big_cmds().collect::<Vec<_>>());
    // Nemmeno la rotella ferma su niente blocca qualcosa.
    m.tocca(AppInput::CrownRotate(0));
}
