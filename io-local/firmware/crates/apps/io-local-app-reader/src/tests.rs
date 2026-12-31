//! Il teleprompter con un telefono finto: quello che si legge, quando, e cosa succede se il telefono sparisce.

use super::*;
use io_local_app_dashboard::update_feed;
use io_local_prove::{Foglio, Regole};
use std::format;
use std::string::{String as Parole, ToString};
use std::sync::{Mutex, MutexGuard};
use std::vec::Vec;

const DT: f32 = 1.0 / 60.0;

/// Le parole del telefono sono una cosa sola per tutte le prove.
static LAVAGNA: Mutex<()> = Mutex::new(());

struct Coppia {
    app: ReaderApp,
    testo: Parole,
    risponde: bool,
    sys: SystemSnapshot,
    cmds: ShellCmdQueue,
    anim: DefaultAnimBank,
    chiesti: Vec<u32>,
    detti: Vec<(f32, u32)>,
    azioni: Vec<(u8, u8)>,
    aperto: usize,
    ora_s: f32,
    _lavagna: MutexGuard<'static, ()>,
}

impl Coppia {
    /// Appena entrati, con questi testi sul telefono.
    fn elenco(testi: &str) -> Self {
        let lavagna = LAVAGNA.lock().unwrap_or_else(|e| e.into_inner());
        update_feed(FIELD_TESTI, testi.as_bytes());
        let mut due = Self {
            app: ReaderApp::new_standby(),
            testo: Parole::new(),
            risponde: true,
            sys: SystemSnapshot { ble_connected: true, ..Default::default() },
            cmds: ShellCmdQueue::new(),
            anim: DefaultAnimBank::new(),
            chiesti: Vec::new(),
            detti: Vec::new(),
            azioni: Vec::new(),
            aperto: 0,
            ora_s: 0.0,
            _lavagna: lavagna,
        };
        due.app.on_enter(&due.sys);
        due
    }

    fn apre(testo: &str, parole_min: u16, carattere: u8, modo: Modo) -> Self {
        let mut due = Self::elenco("");
        due.manda_testo(testo, 0, Lettura { parole_min, carattere, modo });
        due
    }

    /// Aperto e già partito: il conto alla rovescia è passato.
    fn legge(testo: &str, parole_min: u16) -> Self {
        let mut due = Self::apre(testo, parole_min, 16, Modo::DaSolo);
        due.gira(CONTO_S + 0.05, DT);
        due
    }

    fn manda_testo(&mut self, testo: &str, da: u32, passo: Lettura) {
        self.testo = testo.into();
        let meta = BookMeta { book_id: 41, total_bytes: testo.len() as u32, cur_offset: da, title: "Discorso".try_into().unwrap(), chapter: Default::default(), lettura: Some(passo) };
        self.app.on_protocol(&AppPayload::Reader(ReaderMessage::Meta(meta)), &self.sys, &mut self.cmds);
    }

    /// Il telefono risponde come l'app: 340 byte da dove gli si chiede, anche a metà di una lettera, passando dal filo.
    fn manda(&mut self, offset: u32) {
        let da = offset as usize;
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
        self.app.on_protocol(&AppPayload::Reader(arrivato), &self.sys, &mut self.cmds);
    }

    fn gira(&mut self, s: f32, passo_s: f32) {
        for _ in 0..(s / passo_s).round() as usize {
            self.app.tick(passo_s, &self.sys, &mut self.anim, &mut self.cmds);
            self.ora_s += passo_s;
            self.consegna();
            // Quello che si tiene è sempre un pezzo esatto del testo.
            let tenuto = self.app.testo();
            assert!(tenuto.testo().as_bytes() == &self.testo.as_bytes()[tenuto.da as usize..tenuto.fine() as usize], "da {} a {}", tenuto.da, tenuto.fine());
        }
    }

    fn consegna(&mut self) {
        for cmd in core::mem::take(&mut self.cmds) {
            match cmd {
                ShellCmd::RequestReaderChunk { offset, .. } => {
                    self.chiesti.push(offset);
                    if self.risponde {
                        self.manda(offset);
                    }
                }
                ShellCmd::SendReaderProgress(p) => self.detti.push((self.ora_s, p.offset)),
                ShellCmd::SendDashboardAction(a) => {
                    assert_eq!(a.kind, DashboardActionKind::Testo);
                    self.azioni.push((a.arg, a.index));
                }
                ShellCmd::OpenApp { app, .. } => {
                    assert_eq!(app, AppId::Reader);
                    self.aperto += 1;
                }
                altro => panic!("{altro:?}"),
            }
        }
    }

    fn tocca(&mut self, input: AppInput) {
        self.app.on_input(input, &self.sys, &mut self.anim, &mut self.cmds);
    }

    fn segui(&mut self, offset: u32) {
        self.app.on_protocol(&AppPayload::Reader(ReaderMessage::Segui { book_id: 41, offset }), &self.sys, &mut self.cmds);
    }

    fn foglio(&mut self) -> Foglio {
        let (app, sys, anim) = (&mut self.app, &self.sys, &mut self.anim);
        Foglio::di(|p| app.render(p, sys, anim, &mut HitTable::new()))
    }

    fn qui(&self) -> u32 {
        self.app.testo().qui()
    }
}

const REGOLE: Regole = Regole { alta: 24.0, bassa: 14.0, contorni: 0, segni_liberi: false };

/// Un libro con gli accenti, ogni parola diversa.
fn libro(parole: usize) -> Parole {
    (0..parole).map(|n| format!("perché{n}{}", if n % 23 == 22 { ".\n" } else { " " })).collect()
}

// --- L'elenco ---------------------------------------------------------------------------------------

#[test]
fn entrando_c_e_l_elenco_e_si_apre_quello_scelto() {
    let mut due = Coppia::elenco("auto\u{1f}Discorso di Natale, 3 min\u{1f}Ricetta, 42%\u{1f}Uno, due, tre");
    due.gira(0.1, DT);
    assert_eq!(due.azioni, [(0, 0)], "chiede l'elenco una volta sola");
    let foglio = due.foglio();
    foglio.giusto("elenco", REGOLE);
    for parole in ["Discorso di Natale", "3 min", "Ricetta", "42%", "Uno, due, tre"] {
        assert!(foglio.trova(parole).is_some(), "manca {parole:?}: {:?}", foglio.testi());
    }
    due.tocca(AppInput::CrownRotate(1));
    due.tocca(AppInput::CrownPress);
    due.gira(0.1, DT);
    assert_eq!(due.azioni[1..], [(1, 1)]);
    assert!(due.foglio().ha("Un attimo") && due.app.stays_awake());
    due.manda_testo("Ciao a tutti.", 0, Lettura { parole_min: 130, carattere: 22, modo: Modo::DaSolo });
    due.gira(0.1, DT);
    assert!(due.app.legge() && due.aperto == 1 && due.foglio().ha("Ciao a tutti."));
}

#[test]
fn si_sceglie_chi_lo_fa_andare_avanti_e_si_vede_cambiare() {
    let mut due = Coppia::elenco("auto\u{1f}Uno");
    due.tocca(AppInput::CrownRotate(9));
    due.gira(1.0, DT);
    assert!(due.foglio().ha("da solo Va avanti"));
    due.tocca(AppInput::CrownPress);
    due.gira(0.1, DT);
    assert_eq!(due.azioni.last(), Some(&(3, 0)));
    update_feed(FIELD_TESTI, "voce\u{1f}Uno".as_bytes());
    assert!(due.foglio().ha("con la voce Va avanti"));
}

#[test]
fn senza_testi_o_senza_telefono_lo_dice() {
    let mut due = Coppia::elenco("");
    let foglio = due.foglio();
    foglio.giusto("vuoto", REGOLE);
    assert!(foglio.ha("Nessun testo"));
    due.sys.ble_connected = false;
    due.gira(0.1, DT);
    assert!(due.foglio().ha("Telefono non collegato"));
    due.azioni.clear();
    due.sys.ble_connected = true;
    due.gira(0.1, DT);
    assert_eq!(due.azioni, [(0, 0)], "ricollegato, lo richiede");
}

#[test]
fn se_il_telefono_non_manda_quello_scelto_si_torna_all_elenco() {
    let mut due = Coppia::elenco("auto\u{1f}Uno");
    due.tocca(AppInput::CrownPress);
    due.gira(SENZA_TELEFONO_S + 0.1, DT);
    let foglio = due.foglio();
    foglio.giusto("non risponde", REGOLE);
    assert!(foglio.ha(AVVISO));
    due.gira(4.1, DT);
    assert!(due.foglio().ha("Uno") && !due.app.stays_awake());
}

#[test]
fn uscendo_ci_si_ferma_e_si_riprende_dall_elenco_anche_senza_telefono() {
    let mut due = Coppia::legge(&libro(60), 240);
    due.gira(3.0, DT);
    due.app.on_exit();
    let qui = due.qui();
    due.risponde = false;
    update_feed(FIELD_TESTI, "auto\u{1f}Altro\u{1f}Discorso, 0%".as_bytes());
    due.app.on_enter(&due.sys);
    due.gira(0.2, DT);
    assert_eq!(due.qui(), qui, "fermo finché non si riprende");
    let foglio = due.foglio();
    assert_eq!(foglio.testi().iter().filter(|t| **t == "Discorso").count(), 1, "{:?}", foglio.testi());
    due.azioni.clear();
    due.tocca(AppInput::CrownRotate(1));
    due.tocca(AppInput::CrownPress);
    due.gira(0.1, DT);
    assert!(due.app.legge() && due.azioni.is_empty() && due.qui() == qui);
    due.gira(CONTO_S + 2.0, DT);
    assert!(due.qui() > qui);
}

// --- Da solo ----------------------------------------------------------------------------------------

#[test]
fn prima_di_partire_conta_fino_a_tre_col_testo_gia_li() {
    let mut due = Coppia::apre(&libro(60), 240, 22, Modo::DaSolo);
    let mut visti = Vec::new();
    for _ in 0..(CONTO_S / DT) as usize - 2 {
        due.gira(DT, DT);
        let foglio = due.foglio();
        foglio.giusto("conto", REGOLE);
        let detto = foglio.testi().into_iter().find(|t| t.starts_with("Si parte")).unwrap().to_string();
        if visti.last() != Some(&detto) {
            visti.push(detto);
        }
        assert!(foglio.ha("perché0") && due.qui() == 0 && due.app.stays_awake());
    }
    assert_eq!(visti, ["Si parte fra 3", "Si parte fra 2", "Si parte fra 1"]);
    due.gira(1.0, DT);
    assert!(due.qui() > 0 && due.foglio().ha("Da solo"));
}

#[test]
fn ogni_parola_si_accende_una_volta_e_in_ordine_anche_a_pezzi() {
    // Parole tutte diverse e con gli accenti, molto più lunghe del testo che gli occhiali tengono insieme.
    let testo: Parole = (0..1200).map(|n| format!("però{n}{}", if n % 11 == 10 { ".\n" } else { " " })).collect();
    let attese: Vec<&str> = testo.split_whitespace().collect();
    let mut due = Coppia::legge(&testo, 400);
    let mut dette: Vec<Parole> = Vec::new();
    while !due.app.finito() {
        due.gira(DT, DT);
        assert!(due.ora_s < 400.0, "non finisce");
        if let Some(parola) = due.app.parola()
            && dette.last().is_none_or(|p| p != parola)
        {
            dette.push(parola.into());
        }
    }
    // Una parola a cavallo di due pezzi può accendersi prima a metà: conta quella intera.
    let intere: Vec<&str> = dette.iter().map(|p| p.as_str()).filter(|p| attese.contains(p)).collect();
    assert_eq!(intere, attese);
    due.gira(1.0, DT);
    assert_eq!(due.detti.last().unwrap().1, testo.len() as u32, "il telefono sa che è finito");
    let foglio = due.foglio();
    assert!(foglio.trova("Fine").is_some() && foglio.trova("100%").is_some());
    assert!(!due.app.stays_awake() && !due.app.capabilities().continuous_render && due.app.look_in_ms().is_none(), "finito, la lente può riposare");
}

#[test]
fn va_al_passo_chiesto_anche_se_la_lente_si_sveglia_solo_quando_serve() {
    let testo = "parola ".repeat(400);
    // A sessanta fotogrammi, e poi svegliandosi quando lo dice lei: il passo è lo stesso.
    for (parole_min, a_richiesta) in [(120, false), (120, true), (300, false), (300, true)] {
        let mut due = Coppia::legge(&testo, parole_min);
        let (inizio, da) = (due.ora_s, due.qui());
        let mut sveglie = 0;
        while due.ora_s - inizio < 30.0 {
            let dt = if a_richiesta && !due.app.capabilities().continuous_render { due.app.look_in_ms().unwrap() as f32 / 1000.0 } else { DT };
            due.gira(dt, dt);
            sveglie += 1;
        }
        let dette = (due.qui() - da) as f32 / 7.0;
        // «parola» più lo spazio sono 7 lettere su 6 di una parola media.
        let attese = f32::from(parole_min) * 0.5 * 6.0 / 7.0;
        assert!((dette - attese).abs() <= 2.0, "{parole_min} al minuto: {dette} invece di {attese}");
        if a_richiesta && parole_min == 120 {
            assert!(sveglie < 900, "si è svegliata {sveglie} volte in 30 secondi");
        }
    }
}

#[test]
fn un_clic_ferma_e_riparte_la_rotella_va_di_una_riga_e_il_doppio_clic_disfa() {
    let mut due = Coppia::legge(&libro(200), 240);
    due.gira(12.0, DT);
    due.tocca(AppInput::CrownPress);
    let qui = due.qui();
    due.gira(2.0, DT);
    assert!(due.app.fermo() && due.qui() == qui && !due.app.stays_awake() && !due.app.capabilities().continuous_render);
    assert!(due.foglio().ha("In pausa"));
    assert_eq!(due.detti.last().unwrap().1, qui, "dice dove si è fermato");
    let riga = due.app.testo().riga();
    due.tocca(AppInput::CrownRotate(-1));
    assert_eq!(due.app.testo().riga(), riga - 1);
    due.tocca(AppInput::CrownRotate(2));
    assert_eq!(due.app.testo().riga(), riga + 1);
    // Riparte subito, senza ricontare.
    due.tocca(AppInput::CrownPress);
    let qui = due.qui();
    due.gira(1.5, DT);
    assert!(due.qui() > qui && !due.app.fermo());
    due.tocca(AppInput::CrownPress);
    due.app.undo_press();
    assert!(!due.app.fermo(), "un doppio clic è Claude: la pausa del primo si disfa");
}

#[test]
fn il_testo_scorre_liscio_e_la_riga_da_dire_sta_sempre_alla_stessa_altezza() {
    let mut due = Coppia::legge(&libro(300), 300);
    let (mut prima, mut fermi) = (due.app.testo().dove, 0);
    for _ in 0..3_000 {
        due.gira(DT, DT);
        let dove = due.app.testo().dove;
        assert!(dove >= prima - 0.001 && dove - prima < 0.12, "da {prima} a {dove} in un fotogramma");
        if dove == prima {
            fermi += 1;
            let testo = due.app.testo();
            assert_eq!(dove, testo.riga() as f32);
        }
        prima = dove;
    }
    assert!(fermi > 800, "fra una riga e l'altra sta fermo: {fermi}");
}

#[test]
fn ogni_misura_sta_nella_lente_mentre_scorre_e_da_fermi() {
    let testo = "Buonasera a tutti, è un piacere essere qui; oggi parliamo di perché l'università è così \u{ab}grande\u{bb}.\n\nQuesta è un'altra frase, più lunga, che va a capo più volte e finisce con un numero: 1.250 euro!\n".repeat(6);
    for (carattere, righe) in [(16, 5), (18, 4), (22, 4), (26, 3)] {
        let mut due = Coppia::apre(&testo, 300, carattere, Modo::DaSolo);
        let mut viste = 0;
        for _ in 0..1_800 {
            due.gira(DT, DT);
            let foglio = due.foglio();
            foglio.giusto(&format!("misura {carattere}"), REGOLE);
            let basi: std::collections::BTreeSet<i32> = foglio.scritte.iter().filter(|s| s.alpha > 200 && s.h == alte(carattere)).map(|s| s.base as i32).collect();
            viste = viste.max(basi.len());
            // La riga da dire si vede sempre tutta, piena, e comincia dalla parola accesa.
            let accese: Vec<_> = foglio.scritte.iter().filter(|s| s.luce == PIENA && s.h == alte(carattere)).collect();
            assert!(accese.len() == 1 && accese[0].alpha == 255 && accese[0].testo.starts_with(due.app.parola().unwrap()), "{accese:?}");
        }
        assert!(viste >= righe, "misura {carattere}: {viste} righe");
    }
}

#[test]
fn quello_gia_detto_si_spegne_e_quello_che_viene_e_pronto() {
    let mut due = Coppia::apre(&libro(200), 240, 22, Modo::DaSolo);
    due.gira(14.0, DT);
    due.tocca(AppInput::CrownPress);
    due.gira(2.0, DT);
    let foglio = due.foglio();
    let accesa = foglio.scritte.iter().find(|s| s.luce == PIENA && s.h == 20.0).unwrap().clone();
    assert!((accesa.base - 10.0 - RIGA_Y).abs() < 1.0);
    for s in foglio.scritte.iter().filter(|s| s.h == 20.0 && **s != accesa) {
        let detta = s.base < accesa.base - 1.0 || s.base < accesa.base + 1.0 && s.x < accesa.x;
        assert_eq!(s.luce, if detta { LIEVE } else { MEDIA }, "{s:?}");
    }
}

// --- A mano e con la voce ---------------------------------------------------------------------------

#[test]
fn a_mano_va_solo_con_le_mani_e_dopo_tre_minuti_la_lente_si_spegne() {
    let mut due = Coppia::apre(&libro(200), 240, 22, Modo::AMano);
    due.gira(5.0, DT);
    assert!(due.qui() == 0 && due.app.stays_awake() && due.foglio().ha("A mano"));
    due.tocca(AppInput::CrownPress);
    due.gira(1.0, DT);
    assert_eq!(due.app.testo().riga(), 1, "un clic: la riga dopo");
    due.tocca(AppInput::CrownRotate(3));
    due.gira(1.0, DT);
    assert_eq!(due.app.testo().riga(), 4);
    due.app.undo_press();
    assert_eq!(due.app.testo().riga(), 0);
    due.gira(181.0, 0.5);
    assert!(!due.app.stays_awake());
    // Fino in fondo, e un altro scatto è la fine.
    due.gira(1.0, DT);
    for _ in 0..200 {
        due.tocca(AppInput::CrownRotate(1));
        due.gira(0.1, DT);
    }
    assert!(due.app.finito() && due.foglio().ha("Fine 100%") || due.foglio().ha("100% Fine"));
    due.tocca(AppInput::CrownRotate(-1));
    assert!(!due.app.finito());
}

#[test]
fn con_la_voce_va_dove_dice_il_telefono_e_mai_da_solo() {
    let testo = libro(600);
    let mut due = Coppia::apre(&testo, 240, 22, Modo::Voce);
    due.gira(20.0, DT);
    assert!(due.qui() == 0 && due.app.stays_awake() && due.foglio().ha("Segue la voce") && !due.app.senza_telefono());
    // Parola per parola, più in fretta di quanto si legga: arriva dappertutto, chiedendo il seguito.
    let mut byte = 0;
    for parola in testo.split_inclusive([' ', '\n']) {
        due.segui(byte);
        due.gira(0.1, DT);
        assert_eq!(due.qui(), byte, "a {parola:?}");
        byte += parola.len() as u32;
    }
    due.segui(testo.len() as u32);
    due.gira(1.0, DT);
    assert!(due.app.finito());
    // Il punto lo sa già il telefono: gli si dice solo la fine.
    assert_eq!(due.detti.len(), 1, "{:?}", due.detti);
}

#[test]
fn con_la_voce_la_mano_comanda_e_il_telefono_lo_sa() {
    let mut due = Coppia::apre(&libro(300), 240, 22, Modo::Voce);
    due.gira(0.5, DT);
    due.segui(90);
    due.tocca(AppInput::CrownRotate(2));
    due.gira(0.1, DT);
    assert_eq!(due.detti.last().unwrap().1, due.qui());
    due.tocca(AppInput::CrownPress);
    due.gira(0.1, DT);
    let qui = due.qui();
    assert_eq!(due.azioni.last(), Some(&(2, 0)), "in pausa non ascolta");
    due.segui(400);
    due.gira(0.1, DT);
    assert!(due.qui() == qui && due.foglio().ha("In pausa"));
    due.tocca(AppInput::CrownPress);
    due.gira(0.1, DT);
    assert_eq!(due.azioni.last(), Some(&(2, 1)));
    // Una voce più avanti del testo che c'è: ci va appena arriva.
    due.risponde = false;
    let lontano = due.app.testo().fine() + 6;
    due.segui(lontano);
    due.gira(0.1, DT);
    assert_eq!(due.qui(), qui);
}

// --- Il telefono e il testo a pezzi -----------------------------------------------------------------

#[test]
fn se_il_telefono_sparisce_ci_si_ferma_lo_si_dice_e_si_riparte_da_soli() {
    let testo = libro(2_000);
    let mut due = Coppia::legge(&testo, 240);
    due.gira(20.0, DT);
    due.risponde = false;
    while !due.app.senza_telefono() {
        due.gira(1.0, DT);
        assert!(due.ora_s < 140.0, "non si è mai fermato");
    }
    // Prima ha letto tutto quello che aveva.
    let fermo = due.qui();
    assert!(testo[fermo as usize..due.app.testo().fine() as usize].split_whitespace().count() <= 1);
    due.gira(0.1, DT);
    assert_eq!(due.detti.last().unwrap().1, fermo, "dice dove è arrivato");
    assert!(!due.app.fermo() && due.app.stays_awake(), "l'avviso si deve vedere");
    let foglio = due.foglio();
    foglio.giusto("senza telefono", REGOLE);
    assert!(foglio.ha(AVVISO));
    due.gira(5.0, 0.3);
    assert!(!due.app.capabilities().continuous_render && due.app.look_in_ms() == Some(300));
    due.gira(5.0, 0.3);
    assert!(!due.app.stays_awake());
    // Intanto lo richiama, ma non più di una volta ogni secondo e mezzo.
    let prima = due.chiesti.len();
    due.gira(15.0, 0.3);
    assert!((6..=11).contains(&(due.chiesti.len() - prima)), "{}", due.chiesti.len() - prima);
    // Torna: si riparte dalla stessa parola senza toccare niente.
    due.risponde = true;
    due.gira(2.1, 0.3);
    assert!(!due.app.senza_telefono() && due.app.stays_awake());
    assert!(due.qui() >= fermo && due.qui() < fermo + 60);
    due.gira(10.0, DT);
    assert!(due.qui() > fermo + 200 && !due.foglio().ha(AVVISO));
}

#[test]
fn se_non_arriva_nemmeno_il_primo_pezzo_la_lente_puo_spegnersi() {
    let mut due = Coppia::elenco("");
    due.risponde = false;
    due.manda_testo(&libro(50), 0, Lettura { parole_min: 240, carattere: 16, modo: Modo::DaSolo });
    due.gira(9.5, DT);
    assert!(due.app.stays_awake() && due.foglio().ha("Un attimo"));
    due.gira(1.0, DT);
    let foglio = due.foglio();
    foglio.giusto("niente testo", REGOLE);
    assert!(due.app.senza_telefono() && foglio.ha(AVVISO));
    due.gira(10.0, 0.3);
    assert!(!due.app.stays_awake());
    // Un clic lo richiama subito.
    due.risponde = true;
    due.tocca(AppInput::CrownPress);
    assert!(!due.app.fermo() && due.app.stays_awake());
    due.gira(0.6, 0.3);
    assert!(!due.app.senza_telefono() && !due.app.testo().vuoto());
}

#[test]
fn il_punto_si_dice_ogni_dieci_secondi_e_quando_ci_si_ferma() {
    // Un libro lungo: il 2% sono minuti.
    let mut due = Coppia::legge(&libro(9_000), 120);
    due.gira(62.0, DT);
    let ore: Vec<f32> = due.detti.iter().map(|d| d.0).collect();
    assert!((6..=7).contains(&ore.len()) && ore.windows(2).all(|w| w[1] - w[0] < 10.5), "{ore:?}");
    due.tocca(AppInput::CrownPress);
    due.gira(0.1, DT);
    assert_eq!((due.detti.len(), due.detti.last().unwrap().1), (ore.len() + 1, due.qui()));
    due.gira(60.0, DT);
    assert_eq!(due.detti.len(), ore.len() + 1, "da fermi non c'è altro da dire");
}

#[test]
fn si_torna_indietro_fino_all_inizio_anche_oltre_quello_tenuto() {
    let mut due = Coppia::legge(&libro(2_500), 400);
    due.gira(240.0, DT);
    due.tocca(AppInput::CrownPress);
    let partenza = due.qui();
    assert!(partenza > 9_000 && due.app.testo().da > 4_000, "{partenza}");
    let (mut prima, mut giri) = (partenza, 0);
    while due.qui() > 0 {
        due.tocca(AppInput::CrownRotate(-1));
        due.gira(0.1, DT);
        let ora = due.qui();
        assert!(ora <= prima && prima - ora < 200, "da {prima} a {ora}");
        prima = ora;
        giri += 1;
        assert!(giri < 1_000, "fermo a {ora}");
    }
    assert_eq!((due.app.testo().da, due.app.parola()), (0, Some("perché0")));
    // E poi di nuovo avanti, chiedendo ancora il testo buttato per fare posto.
    due.tocca(AppInput::CrownPress);
    due.gira(240.0, DT);
    assert!(due.qui() > 9_000, "{}", due.qui());
}

#[test]
fn una_girata_forte_indietro_si_finisce_appena_arriva_il_testo_e_una_risposta_tarda_non_sposta_niente() {
    let mut due = Coppia::legge(&libro(2_500), 400);
    due.gira(240.0, DT);
    due.tocca(AppInput::CrownPress);
    due.risponde = false;
    while due.app.testo().riga() > 3 {
        due.tocca(AppInput::CrownRotate(-1));
    }
    due.tocca(AppInput::CrownRotate(-9));
    let in_cima = due.qui();
    assert!(due.app.testo().da > 0 && in_cima - due.app.testo().da < 30);
    due.gira(0.5, DT);
    due.risponde = true;
    let fine = due.app.testo().fine();
    due.gira(3.0, DT);
    assert!(due.qui() + 135 <= in_cima, "da {in_cima} a {}", due.qui());
    // La coda è stata buttata: la risposta a una domanda fatta prima arriva adesso.
    assert!(due.app.testo().fine() < fine);
    let ora = (due.qui(), due.app.testo().da, due.app.testo().fine());
    due.manda(fine);
    due.gira(0.2, DT);
    assert_eq!((due.qui(), due.app.testo().da, due.app.testo().fine()), ora);
}

#[test]
fn gesti_a_caso_col_telefono_che_va_e_viene_non_rompono_niente() {
    let testo = libro(1_500);
    for giro in 0..12u32 {
        let modo = Modo::da((giro % 3) as u8);
        let mut due = Coppia::elenco("auto\u{1f}Uno, 2 min\u{1f}Discorso, 10%\u{1f}Tre");
        due.manda_testo(&testo, 0, Lettura { parole_min: 300, carattere: [16, 18, 22, 26][giro as usize % 4], modo });
        let mut caso = 0x9E37_79B9u32.wrapping_mul(giro + 1);
        for _ in 0..500 {
            caso = caso.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            match (caso >> 24) % 12 {
                0..=2 => due.tocca(AppInput::CrownRotate(((caso >> 8) % 15) as i16 as i8 as _)),
                3..=5 => due.tocca(AppInput::CrownRotate(-(((caso >> 8) % 15) as i16 as i8 as i32) as _)),
                6 => due.tocca(AppInput::CrownPress),
                7 => due.app.undo_press(),
                8 => due.risponde = !due.risponde,
                9 => due.segui((caso >> 8) % (testo.len() as u32 + 20)),
                10 => {
                    due.app.on_exit();
                    due.app.on_enter(&due.sys);
                }
                _ => due.manda_testo(&testo, (caso >> 8) % testo.len() as u32 & !7, Lettura { parole_min: 300, carattere: 22, modo }),
            }
            due.gira([0.016, 0.05, 0.4, 1.0][(caso >> 4) as usize % 4], [0.016, 0.05, 0.1, 1.0][(caso >> 4) as usize % 4]);
            due.foglio().giusto("a caso", REGOLE);
        }
    }
}

#[test]
fn un_altro_alfabeto_si_legge_col_carattere_di_riserva() {
    let mut due = Coppia::apre(&"第一章 绯红 痛！好痛！ ".repeat(20), 120, 22, Modo::DaSolo);
    due.gira(3.0, DT);
    let foglio = due.foglio();
    assert!(foglio.scritte.iter().any(|s| s.riserva && s.testo.contains("好痛")));
    assert!(foglio.scritte.iter().all(|s| s.destra() <= 536.0), "{:?}", foglio.scritte);
}

/// La testa non fa niente: né un cenno, né un movimento.
#[test]
fn la_testa_non_fa_niente() {
    let mut due = Coppia::apre(&libro(200), 240, 22, Modo::AMano);
    due.gira(1.0, DT);
    let prima = due.foglio().scritte;
    due.tocca(AppInput::NodConfirm);
    for n in 0..100 {
        due.tocca(AppInput::ImuMotion { yaw_deg: n as f32, pitch_deg: -30.0, roll_deg: 25.0, yaw_rate_dps: 90.0, pitch_rate_dps: 90.0, dt_s: 0.01 });
    }
    due.gira(DT, DT);
    assert_eq!(due.foglio().scritte, prima);
    assert!(!due.app.capabilities().uses_imu_spatial && !due.app.capabilities().allow_nod_confirm && !due.app.capabilities().imu_pointer);
}
